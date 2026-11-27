//! Normalize Oxlint byte spans and explicitly equivalent rule IDs.
use crate::Result;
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

fn rule(path: &Path, code: Option<&str>) -> String {
    let lang = match path.extension().and_then(|e| e.to_str()) {
        Some("ts" | "mts" | "cts" | "tsx") => "typescript",
        _ => "javascript",
    };
    match code {
        Some("eslint(curly)") => format!("{lang}:S121"),
        Some("eslint(no-debugger)") => format!("{lang}:S1525"),
        Some("eslint(no-extra-semi)") => format!("{lang}:S1116"),
        Some(key) => format!("oxlint:{key}"),
        None => "oxlint:diagnostic".into(),
    }
}

// Resolve rule IDs through the same mapping as scan(), but only for rules the pinned binary ships.
pub fn rules() -> Result<Vec<String>> {
    let output = Command::new(option_env!("OXLINT_BIN").unwrap_or("oxlint"))
        .args(["--rules", "-f", "json"])
        .output()?;
    if !output.status.success() {
        return Err("could not list Oxlint rules".into());
    }
    #[derive(Deserialize)]
    struct Rule {
        scope: String,
        value: String,
    }
    let mut ids = Vec::new();
    for r in serde_json::from_slice::<Vec<Rule>>(&output.stdout)? {
        let code = format!("{}({})", r.scope, r.value);
        for extension in ["sample.js", "sample.ts"] {
            let id = rule(Path::new(extension), Some(&code));
            if !id.starts_with("oxlint:") {
                ids.push(id);
            }
        }
    }
    Ok(ids)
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

pub fn scan(root: &Path, batch: &[String]) -> Result<Vec<Value>> {
    let output = Command::new(option_env!("OXLINT_BIN").unwrap_or("oxlint"))
        .current_dir(root)
        .env(
            "OXLINT_TSGOLINT_PATH",
            option_env!("TSGOLINT_BIN").unwrap_or("tsgolint"),
        )
        .args([
            "--type-aware",
            "--disable-nested-config",
            "-c",
            option_env!("OXLINT_CONFIG")
                .unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/oxlint.json")),
            "--no-ignore",
            "--format",
            "json",
            "--",
        ])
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
            let rule = rule(Path::new(path), diag.code.as_deref());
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
