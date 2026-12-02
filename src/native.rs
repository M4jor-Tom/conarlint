//! Source-wide physical metrics. They diagnose large files; they never limit input.
use crate::{Result, Rules};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn source_text(bytes: Vec<u8>, lang: &str) -> Result<String> {
    // A cookie can occur on either of the first two physical lines. Three fields
    // cover the second line even when CRLF separates it from the first.
    let encoded_python = lang == "python"
        && (bytes.starts_with(b"\xef\xbb\xbf")
            || bytes
                .split(|&b| matches!(b, b'\r' | b'\n'))
                .take(3)
                .any(|line| line.windows(6).any(|s| s == b"coding")));
    if !encoded_python {
        return Ok(String::from_utf8(bytes)?);
    }
    // Let Python interpret the cookie, aliases and BOM; never import the scanned source.
    // ponytail: one process per candidate file; batch only if cookie-heavy trees warrant it.
    let mut child = Command::new(option_env!("PYTHON_BIN").unwrap_or("python3"))
        .args(["-IS", "-c", include_str!("decode_python.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = child.stdin.take().unwrap().write_all(&bytes);
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .to_owned()
            .into());
    }
    sent?;
    Ok(String::from_utf8(out.stdout)?)
}

fn physical_lines(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let end = text.find(['\r', '\n']).unwrap_or(text.len());
        let (line, rest) = text.split_at(end);
        text = rest
            .strip_prefix("\r\n")
            .unwrap_or_else(|| rest.get(1..).unwrap_or(""));
        Some(line)
    })
}

pub fn scan(root: &Path, paths: &[String], lang: &str, rules: &Rules) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for path in paths {
        let bytes = fs::read(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
        let size = bytes.len();
        let text = source_text(bytes, lang).map_err(|e| format!("{path}: {e}"))?;
        for (&id, args) in rules {
            let [value] = args.as_slice() else {
                return Err("expected one maximum".into());
            };
            let limit = value.as_u64().ok_or("expected an integer maximum")?;
            let mut measure = |count: usize, unit: &str, line: Option<usize>| {
                if count as u64 > limit {
                    let mut row = json!({"rule":format!("{lang}:{id}"), "path":path,
                        "message":format!("{count} {unit} (maximum {limit}).")});
                    if let Some(line) = line {
                        row["line"] = line.into();
                    }
                    rows.push(row);
                }
            };
            match id {
                "FileBytes" => measure(size, "bytes", None),
                "PhysicalFileLines" => {
                    measure(physical_lines(&text).count(), "physical lines", None)
                }
                "LineColumns" => {
                    for (i, line) in physical_lines(&text).enumerate() {
                        measure(line.chars().count(), "source columns", Some(i + 1));
                    }
                }
                _ => return Err(format!("unknown native binding {id}").into()),
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_lines_split_only_cr_lf_and_crlf() {
        for (text, expected) in [
            ("", vec![]),
            ("\r", vec![""]),
            ("\r\n\n\r", vec!["", "", ""]),
            ("a\rb\r\nc\nd\u{2028}e", vec!["a", "b", "c", "d\u{2028}e"]),
        ] {
            assert_eq!(physical_lines(text).collect::<Vec<_>>(), expected);
        }
    }
}
