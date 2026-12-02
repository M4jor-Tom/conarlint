//! Normalize Oxlint byte spans and explicitly equivalent rule IDs.
use crate::{Result, Rules};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

#[derive(Deserialize)]
struct Report {
    number_of_files: usize,
    diagnostics: Vec<Diagnostic>,
}
#[derive(Deserialize)]
struct Diagnostic {
    filename: String,
    code: Option<String>,
    message: String,
    labels: Vec<Label>,
}
#[derive(Deserialize)]
struct Label {
    span: Span,
}
#[derive(Deserialize)]
struct Span {
    offset: usize,
    length: usize,
}

// Oxlint spans are byte offsets. JSON locations use ECMAScript line terminators
// and UTF-16 columns, not bytes or terminal display columns.
fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            source
                .match_indices(['\r', '\n', '\u{2028}', '\u{2029}'])
                .filter(|(i, c)| *c != "\r" || source.as_bytes().get(i + 1) != Some(&b'\n'))
                .map(|(i, c)| i + c.len()),
        )
        .collect()
}

pub fn scan(root: &Path, batch: &[String], lang: &str, rules: &Rules) -> Result<Vec<Value>> {
    let mut config: Value = serde_json::from_str(include_str!("../oxlint.json"))?;
    for (&id, args) in rules {
        match (id, args.as_slice()) {
            ("S121", [mode, consistent]) => {
                let mut options = vec![json!("warn"), mode.clone()];
                if consistent.as_bool().ok_or("invalid consistency setting")? {
                    options.push(json!("consistent"));
                }
                config["rules"]["curly"] = Value::Array(options);
            }
            ("PhysicalFunctionLines", [limit]) => {
                let plugin =
                    option_env!("FUNCTION_LINES_PLUGIN").ok_or("missing function-lines plugin")?;
                config["jsPlugins"] = json!([plugin]);
                config["rules"]["conarlint/function-lines"] = json!(["warn", limit]);
            }
            _ => return Err(format!("unknown Oxlint binding {id}").into()),
        }
    }
    let file = tempfile::Builder::new().suffix(".json").tempfile()?;
    serde_json::to_writer(file.as_file(), &config)?;
    let output = Command::new(option_env!("OXLINT_BIN").unwrap_or("oxlint"))
        .current_dir(root)
        .args(["--disable-nested-config", "-c"])
        .arg(file.path())
        .args(["--no-ignore", "--format", "json", "--"])
        .args(batch)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "oxlint {}: {} {}",
            output.status,
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        )
        .into());
    }
    let mut report: Report = serde_json::from_slice(&output.stdout)?;
    if report.number_of_files != batch.len() {
        return Err("oxlint returned an incomplete file inventory".into());
    }
    // Only group by file here; the dispatcher orders all emitted findings.
    report
        .diagnostics
        .sort_by(|a, b| a.filename.cmp(&b.filename));
    let mut rows = Vec::new();
    for group in report.diagnostics.chunk_by(|a, b| a.filename == b.filename) {
        let path = &group[0].filename;
        if batch.binary_search(path).is_err() {
            return Err(format!("unexpected oxlint path: {path}").into());
        }
        let source = fs::read_to_string(root.join(path))?;
        let starts = line_starts(&source);
        let pos = |i: usize| -> Result<(usize, usize)> {
            let line = starts.partition_point(|&start| start <= i);
            let text = source
                .get(starts[line - 1]..i)
                .ok_or("invalid oxlint source offset")?;
            Ok((line, text.encode_utf16().count()))
        };
        for diag in group {
            let rule = match diag.code.as_deref() {
                Some("eslint(curly)") => format!("{lang}:S121"),
                Some("conarlint(function-lines)") => format!("{lang}:PhysicalFunctionLines"),
                other => {
                    return Err(format!(
                        "unexpected Oxlint diagnostic: {other:?}: {}",
                        diag.message
                    )
                    .into());
                }
            };
            let Some(label) = diag.labels.first() else {
                rows.push(json!({"rule":rule,"path":path,"message":diag.message}));
                continue;
            };
            let (line, col) = pos(label.span.offset)?;
            let (end_line, end_col) = pos(label
                .span
                .offset
                .checked_add(label.span.length)
                .ok_or("invalid oxlint range")?)?;
            rows.push(json!({"rule":rule, "path":path, "message":diag.message, "startLine":line, "startColumn":col, "endLine":end_line, "endColumn":end_col}));
        }
    }
    Ok(rows)
}
