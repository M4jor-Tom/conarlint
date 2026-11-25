mod s121;

use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, error::Error, fs, io, path::Path, process::Command};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const RULES: [&str; 6] = [
    "python:S1131",
    "python:OneStatementPerLine",
    "python:S3358",
    "python:S1142",
    "typescript:S121",
    "javascript:S121",
];
const HELP: &str = "conarlint [--rule KEY] [REPOSITORY]\nPrint Python, TypeScript and JavaScript findings as JSON. Default directory: .";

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
#[derive(Deserialize)]
struct Range {
    start: Pos,
    end: Pos,
}
#[derive(Deserialize)]
struct Pos {
    line: usize,
    column: usize,
}

fn utf16_column(lines: &[&str], pos: &Pos) -> Result<usize> {
    let line = lines
        .get(pos.line.checked_sub(1).ok_or("invalid source line")?)
        .ok_or("source line out of range")?;
    let byte = line
        .char_indices()
        .map(|(i, _)| i)
        .chain([line.len()])
        .nth(pos.column)
        .ok_or("source column out of range")?;
    Ok(line[..byte].encode_utf16().count())
}

fn findings(root: &Path, file: File, selected: Option<&str>) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let issues: Vec<_> = file
        .issues
        .into_iter()
        .filter(|i| {
            RULES.contains(&i.rule_key.as_str()) && selected.is_none_or(|s| s == i.rule_key)
        })
        .collect();
    let has_range = |key: &str| matches!(key, "python:S3358" | "python:S1142");
    let source = if issues.iter().any(|i| has_range(&i.rule_key)) {
        fs::read_to_string(root.join(&file.path))?
            .replace("\r\n", "\n")
            .replace('\r', "\n")
    } else {
        String::new()
    };
    let lines: Vec<_> = source.split('\n').collect();
    for issue in issues {
        let mut row = json!({"rule": issue.rule_key, "path": file.path, "message": issue.message});
        let Range { start, end } = issue.range;
        if has_range(&issue.rule_key) {
            row["startLine"] = start.line.into();
            row["startColumn"] = utf16_column(&lines, &start)?.into();
            row["endLine"] = end.line.into();
            row["endColumn"] = utf16_column(&lines, &end)?.into();
        } else {
            // The reference checks emit line issues, not a range of characters.
            row["line"] = start.line.into();
        }
        result.push(row);
    }
    Ok(result)
}

fn scan(root: &Path, selected: Option<&str>) -> Result<Vec<Value>> {
    if !root.is_dir() {
        return Err(format!("not a directory: {}", root.display()).into());
    }
    let mut paths = Vec::new();
    let mut scripts = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .parents(false)
        .git_global(false)
        .require_git(false)
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | ".venv" | "__pycache__" | "node_modules")
            )
        })
        .build();
    for entry in walker {
        let entry = entry?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let dest = if path.extension().is_some_and(|e| e == "py")
            && selected.is_none_or(|k| k.starts_with("python:"))
        {
            &mut paths
        } else if s121::rule(path).is_some_and(|k| selected.is_none_or(|s| s == k)) {
            &mut scripts
        } else {
            continue;
        };
        dest.push(
            path.strip_prefix(root)?
                .to_str()
                .ok_or("non-UTF-8 source path")?
                .to_owned(),
        );
    }
    paths.sort();
    let mut out = Vec::new();
    for batch in paths.chunks(24) {
        let output = Command::new(option_env!("HOONARQUBE_BIN").unwrap_or("hoonarqube"))
            .current_dir(root)
            .args(["analyze", "--json", "--"])
            .args(batch)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "engine {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        let report: Report = serde_json::from_slice(&output.stdout)?;
        if report.schema_version != 1 {
            return Err("unexpected engine report version".into());
        }
        if report.files.len() != batch.len() {
            return Err("engine returned an incomplete file inventory".into());
        }
        let mut files: BTreeMap<_, _> = report
            .files
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        for path in batch {
            let file = files
                .remove(path)
                .ok_or_else(|| format!("engine did not analyze {path}"))?;
            out.extend(findings(root, file, selected)?);
        }
    }
    scripts.sort();
    for batch in scripts.chunks(24) {
        out.extend(s121::scan(root, batch)?);
    }
    out.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(out)
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (rule, path) = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--help" | "-h"] => {
            println!("{HELP}\nRules: {}", RULES.join(", "));
            return Ok(());
        }
        ["--version"] => {
            println!("conarlint {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [] => (None, "."),
        [path] if !path.starts_with('-') => (None, *path),
        ["--rule", r, path] if RULES.contains(r) => (Some(*r), *path),
        ["--rule", r] if RULES.contains(r) => (Some(*r), "."),
        _ => return Err(format!("{HELP}\nSupported rules: {}", RULES.join(", ")).into()),
    };
    let rows = scan(&fs::canonicalize(path)?, rule)?;
    serde_json::to_writer_pretty(io::stdout().lock(), &rows)?;
    println!();
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("conarlint: {e}");
        std::process::exit(2);
    }
}
