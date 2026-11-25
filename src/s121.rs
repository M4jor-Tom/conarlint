//! S121 delegates to ESLint's `curly`. Use Oxlint's Rust implementation,
//! not the generic Hoonarqube diagnostic (which mislabels else and for-of).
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

pub fn rule(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()? {
        "js" | "mjs" | "cjs" | "jsx" => Some("javascript:S121"),
        "ts" | "mts" | "cts" | "tsx" => Some("typescript:S121"),
        _ => None,
    }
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
        .args([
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
    report.diagnostics.sort_by(|a, b| {
        a.filename.cmp(&b.filename).then_with(|| {
            a.labels
                .first()
                .map(|l| l.span.offset)
                .cmp(&b.labels.first().map(|l| l.span.offset))
        })
    });
    let mut rows = Vec::new();
    for group in report.diagnostics.chunk_by(|a, b| a.filename == b.filename) {
        let path = &group[0].filename;
        if !batch.contains(path) {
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
            if diag.code.as_deref() != Some("eslint(curly)") {
                return Err(format!("{path}: {}", diag.message).into());
            }
            let [label] = diag.labels.as_slice() else {
                return Err("unexpected curly diagnostic labels".into());
            };
            let (line, col) = pos(label.span.offset)?;
            let (end_line, end_col) = pos(label
                .span
                .offset
                .checked_add(label.span.length)
                .ok_or("invalid oxlint range")?)?;
            rows.push(json!({"rule":rule(Path::new(path)), "path":path, "message":diag.message, "startLine":line, "startColumn":col, "endLine":end_line, "endColumn":end_col}));
        }
    }
    Ok(rows)
}
