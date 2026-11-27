use crate::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[derive(Deserialize)]
struct Report {
    schema_version: u32,
    files: Vec<File>,
}
#[derive(Deserialize)]
struct File {
    path: String,
    issues: Vec<Issue>,
}
#[derive(Deserialize)]
struct Issue {
    rule_key: String,
    message: String,
    range: Range,
}
#[derive(Deserialize, Copy, Clone)]
struct Pos {
    line: usize,
    column: usize,
}
#[derive(Deserialize)]
struct Range {
    start: Pos,
    end: Pos,
}

fn column(lines: &[&str], p: Pos) -> Result<usize> {
    let line = lines
        .get(p.line.checked_sub(1).ok_or("invalid line")?)
        .ok_or("line out of range")?;
    let byte = line
        .char_indices()
        .map(|(i, _)| i)
        .chain([line.len()])
        .nth(p.column)
        .ok_or("column out of range")?;
    Ok(line[..byte].encode_utf16().count())
}

fn run(root: &Path, paths: &[String], options: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(option_env!("HOONARQUBE_BIN").unwrap_or("hoonarqube"))
        .current_dir(root)
        .arg("analyze")
        .args(options)
        .arg("--")
        .args(paths)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(output.stdout)
}

// The independent GitHub quality profile only exports SARIF (one-based Unicode code points).
fn github(root: &Path, paths: &[String], files: &mut BTreeMap<String, Vec<Issue>>) -> Result<()> {
    let data: Value = serde_json::from_slice(&run(
        root,
        paths,
        &["--profile", "github-code-quality", "--format", "sarif"],
    )?)?;
    let runs = data["runs"].as_array().ok_or("missing SARIF runs")?;
    let [run] = runs.as_slice() else {
        return Err("unexpected SARIF runs".into());
    };
    if run["columnKind"] != "unicodeCodePoints" {
        return Err("unexpected SARIF columns".into());
    }
    let mut uris = BTreeMap::new();
    for path in paths {
        let uri: String = path
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        uris.insert(uri, path);
    }
    for r in run["results"].as_array().ok_or("missing SARIF results")? {
        let loc = &r["locations"][0]["physicalLocation"];
        let path = uris
            .get(
                loc["artifactLocation"]["uri"]
                    .as_str()
                    .ok_or("missing URI")?,
            )
            .ok_or("unknown SARIF path")?;
        let n = |k: &str| {
            loc["region"][k]
                .as_u64()
                .filter(|n| *n > 0)
                .map(|n| n as usize)
                .ok_or("invalid SARIF position")
        };
        files.get_mut(*path).ok_or("missing file")?.push(Issue {
            rule_key: format!(
                "hoonarqube:{}",
                r["ruleId"].as_str().ok_or("missing SARIF rule")?
            ),
            message: r["message"]["text"]
                .as_str()
                .ok_or("missing SARIF message")?
                .into(),
            range: Range {
                start: Pos {
                    line: n("startLine")?,
                    column: n("startColumn")? - 1,
                },
                end: Pos {
                    line: n("endLine")?,
                    column: n("endColumn")? - 1,
                },
            },
        });
    }
    Ok(())
}

pub fn scan(root: &Path, paths: &[String]) -> Result<Vec<Value>> {
    let bytes = run(
        root,
        paths,
        &["--profile", "strict", "--json", "--python-project", "."],
    )?;
    let report: Report = serde_json::from_slice(&bytes)?;
    if report.schema_version != 1 || report.files.len() != paths.len() {
        return Err("invalid report inventory/version".into());
    }
    let mut files: BTreeMap<_, _> = report
        .files
        .into_iter()
        .map(|f| (f.path, f.issues))
        .collect();
    github(root, paths, &mut files)?;
    let mut rows = Vec::new();
    for path in paths {
        let issues = files
            .remove(path)
            .ok_or_else(|| format!("missing {path}"))?;
        if issues.is_empty() {
            continue;
        }
        let source = fs::read_to_string(root.join(path))?
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let lines: Vec<_> = source.split('\n').collect();
        for i in issues {
            let Range { start, end } = i.range;
            let mut row = json!({"path":path, "rule":i.rule_key, "message":i.message});
            if (start.line, start.column, end.line, end.column) != (0, 0, 0, 0) {
                if matches!(
                    i.rule_key.as_str(),
                    "python:S1131" | "python:OneStatementPerLine"
                ) {
                    row["line"] = start.line.into();
                } else {
                    row["startLine"] = start.line.into();
                    row["startColumn"] = column(&lines, start)
                        .map_err(|e| {
                            format!(
                                "{path}: {}: {e} at {}:{}",
                                i.rule_key, start.line, start.column
                            )
                        })?
                        .into();
                    row["endLine"] = end.line.into();
                    row["endColumn"] = column(&lines, end)
                        .map_err(|e| {
                            format!("{path}: {}: {e} at {}:{}", i.rule_key, end.line, end.column)
                        })?
                        .into();
                }
            }
            rows.push(row);
        }
    }
    Ok(rows)
}
