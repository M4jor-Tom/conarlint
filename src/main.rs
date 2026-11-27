mod catalog;
mod findings;
mod hoon;
mod oxlint;

use findings::Reports;
use ignore::WalkBuilder;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs, io,
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const HELP: &str = "conarlint [--rule KEY] [REPOSITORY]\nPrint findings as JSON. Default directory: .; --rule filters by qualified rule ID.";

fn sonar(bin: &str, root: &Path, paths: &[String]) -> Result<Vec<Value>> {
    let mut child = Command::new(bin)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = serde_json::to_writer(child.stdin.take().unwrap(), paths);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(format!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    sent?;
    let mut files: BTreeMap<String, Vec<Value>> = serde_json::from_slice(&output.stdout)?;
    let mut rows = Vec::new();
    for path in paths {
        for mut row in files
            .remove(path)
            .ok_or_else(|| format!("missing {path}"))?
        {
            if row["message"].as_str().is_none() || row["rule"].as_str().is_none() {
                return Err("invalid diagnostic".into());
            }
            row["path"] = path.as_str().into();
            rows.push(row);
        }
    }
    if !files.is_empty() {
        return Err("unexpected files in report".into());
    }
    Ok(rows)
}

type Scan = fn(&Path, &[String]) -> Result<Vec<Value>>;
struct Engine {
    name: &'static str,
    applies: fn(&str) -> bool,
    scan: Scan,
    registered: fn() -> Result<Vec<String>>,
}
fn script(ext: &str) -> bool {
    matches!(
        ext,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts"
    )
}
// Trust order is reviewed by maintainers, never computed at runtime.
// Native checks register Rust functions with the same signature as these adapters.
const ENGINES: &[Engine] = &[
    Engine {
        name: "oxlint",
        applies: script,
        scan: oxlint::scan,
        registered: oxlint::rules,
    },
    Engine {
        name: "sonarjs",
        applies: script,
        scan: |r, p| sonar(option_env!("SONARJS_BIN").unwrap_or("sonarjs"), r, p),
        registered: || {
            let hooks: Vec<Value> = serde_json::from_slice(&fs::read(
                option_env!("SONARJS_RULES").ok_or("missing SonarJS hooks")?,
            )?)?;
            hooks
                .iter()
                .map(|h| {
                    let lang = match h["language"].as_str() {
                        Some("JS_TS_LANGUAGE_JS") => "javascript",
                        Some("JS_TS_LANGUAGE_TS") => "typescript",
                        _ => return Err("unknown hook language".into()),
                    };
                    Ok(format!(
                        "{lang}:{}",
                        h["key"].as_str().ok_or("missing hook key")?
                    ))
                })
                .collect()
        },
    },
    Engine {
        name: "sonarpython",
        registered: || {
            Ok(serde_json::from_slice(&fs::read(
                option_env!("SONARPYTHON_RULES").ok_or("missing SonarPython checks")?,
            )?)?)
        },
        applies: |ext| ext == "py",
        scan: |r, p| {
            sonar(
                option_env!("SONARPYTHON_BIN").unwrap_or("sonarpython"),
                r,
                p,
            )
        },
    },
    Engine {
        name: "hoonarqube",
        applies: |ext| script(ext) || ext == "py",
        scan: hoon::scan,
        // The upstream catalog is not a list of executable checks. Use observed diagnostics.
        registered: || Ok(Vec::new()),
    },
];

fn dispatch(root: &Path, mut receive: impl FnMut(&Engine, Vec<Value>)) -> Result<()> {
    if !root.is_dir() {
        return Err(format!("not a directory: {}", root.display()).into());
    }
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
    let mut inputs = vec![Vec::new(); ENGINES.len()];
    for entry in walker {
        let entry = entry?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        for (e, paths) in ENGINES.iter().zip(&mut inputs) {
            if (e.applies)(ext) {
                paths.push(
                    path.strip_prefix(root)?
                        .to_str()
                        .ok_or("non-UTF-8 source path")?
                        .to_owned(),
                );
            }
        }
    }
    for (e, mut paths) in ENGINES.iter().zip(inputs) {
        if paths.is_empty() {
            continue;
        }
        paths.sort();
        let rows = (e.scan)(root, &paths).map_err(|err| format!("{}: {err}", e.name))?;
        if env::var_os("CONARLINT_TRACE").is_some() {
            eprintln!(
                "completed {}: {} files, {} findings",
                e.name,
                paths.len(),
                rows.len()
            );
        }
        receive(e, rows);
    }
    Ok(())
}

fn scan(root: &Path, selected: Option<&str>) -> Result<Vec<Value>> {
    let mut reports = Reports::default();
    dispatch(root, |e, rows| reports.add(e.name, rows))?;
    Ok(reports.finish(selected))
}

fn engine_rules(root: &Path) -> Result<()> {
    let mut ids: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for e in ENGINES {
        ids.insert(e.name, (e.registered)()?.into_iter().collect());
    }
    dispatch(root, |e, rows| {
        ids.get_mut(e.name).unwrap().extend(
            rows.into_iter()
                .map(|r| r["rule"].as_str().unwrap().to_owned()),
        )
    })?;
    serde_json::to_writer(io::stdout().lock(), &ids)?;
    println!();
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (rule, path) = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--engine-rules", path] => return engine_rules(&fs::canonicalize(path)?),
        ["--dump-detections"] => return catalog::dump(io::BufWriter::new(io::stdout().lock())),
        ["--help" | "-h"] => {
            println!(
                "{HELP}\n--dump-detections  Export the sorted detection catalog.\n--engine-rules REPOSITORY  List registered and observed rule IDs by engine."
            );
            return Ok(());
        }
        ["--version"] => {
            println!("conarlint {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [] => (None, "."),
        [path] if !path.starts_with('-') => (None, *path),
        ["--rule", r, tail @ ..]
            if tail.len() <= 1
                && r.split_once(':')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) =>
        {
            (Some(*r), tail.first().copied().unwrap_or("."))
        }
        _ => return Err(HELP.into()),
    };
    serde_json::to_writer_pretty(io::stdout().lock(), &scan(&fs::canonicalize(path)?, rule)?)?;
    println!();
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("conarlint: {e}");
        std::process::exit(2);
    }
}
