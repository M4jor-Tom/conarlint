mod catalog;
mod coverage;
mod findings;
mod native;
mod oxlint;
mod settings;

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
const HELP: &str = "conarlint [--rule KEY] [REPOSITORY]\nPrint findings as JSON. Default directory: .; --rule filters by qualified rule ID.\nconarlint --summarized [REPOSITORY]\nRun the scan and list passing/ran/catalog rules per extension.\nconarlint --coverage [--detailed] [REPOSITORY]\nList supported/catalog rules per extension without running analyzers.";

fn sonar(
    bin: &str,
    root: &Path,
    paths: &[String],
    lang: &str,
    rules: &Rules,
) -> Result<Vec<Value>> {
    let mut child = Command::new(bin)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = serde_json::to_writer(
        child.stdin.take().unwrap(),
        &serde_json::json!({"paths":paths, "language":lang, "rules":rules}),
    );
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

type Rules = BTreeMap<&'static str, Vec<Value>>;
type Scan = fn(&Path, &[String], &str, &Rules) -> Result<Vec<Value>>;
struct Engine {
    name: &'static str,
    languages: &'static [&'static str],
    // Public rule and the ordered, typed policy arguments for its adapter.
    checks: &'static [(&'static str, &'static [&'static str])],
    scan: Scan,
}
const SCRIPT: &[&str] = &["javascript", "typescript"];
// Trust order is reviewed by maintainers, never computed at runtime (ADR 0001).
const ENGINES: &[Engine] = &[
    Engine {
        name: "oxlint",
        languages: SCRIPT,
        checks: &[
            ("S121", &["controlBodyBraces", "consistentBranchBraces"]),
            ("PhysicalFunctionLines", &["maxFunctionLines"]),
        ],
        scan: oxlint::scan,
    },
    Engine {
        name: "sonarjs",
        languages: SCRIPT,
        checks: &[("S3776", &["maxCognitiveComplexity"])],
        scan: |r, p, l, c| sonar(option_env!("SONARJS_BIN").unwrap_or("sonarjs"), r, p, l, c),
    },
    Engine {
        name: "sonarpython",
        languages: &["python"],
        checks: &[
            ("PhysicalFunctionLines", &["maxFunctionLines"]),
            ("S3358", &[]),
            ("S1131", &[]),
            ("OneStatementPerLine", &["maxStatementsPerLine"]),
            ("S1142", &["maxReturnsOrYields"]),
            ("S3776", &["maxCognitiveComplexity"]),
        ],
        scan: |r, p, l, c| {
            sonar(
                option_env!("SONARPYTHON_BIN").unwrap_or("sonarpython"),
                r,
                p,
                l,
                c,
            )
        },
    },
    Engine {
        name: "native",
        languages: settings::LANGUAGES,
        checks: &[
            ("FileBytes", &["maxFileBytes"]),
            ("PhysicalFileLines", &["maxFileLines"]),
            ("LineColumns", &["maxLineColumns"]),
        ],
        scan: native::scan,
    },
];

fn policy_bindings() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let mut bindings = Vec::new();
    for e in ENGINES {
        for &lang in e.languages {
            for &(rule, keys) in e.checks {
                bindings.extend(keys.iter().map(|&key| (lang, key, e.name, rule)));
            }
        }
    }
    bindings
}

fn visit_files(
    root: &Path,
    config: &settings::Config,
    mut visit: impl FnMut(&Path) -> Result<()>,
) -> Result<()> {
    if !root.is_dir() {
        return Err(format!("not a directory: {}", root.display()).into());
    }
    let config_error = |err| format!("{}: {err}", root.join(settings::FILE_NAME).display());
    let walker = WalkBuilder::new(root)
        .overrides(config.path_overrides(root).map_err(config_error)?)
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
        if entry.file_type().is_some_and(|t| t.is_file()) {
            visit(entry.path())?;
        }
    }
    Ok(())
}

fn dispatch(
    root: &Path,
    mut observe_path: impl FnMut(&Path) -> Result<()>,
    mut receive: impl FnMut(&Engine, Vec<Value>),
) -> Result<()> {
    let config = settings::Config::load(root)?;
    let mut inputs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    visit_files(root, &config, |path| {
        observe_path(path)?;
        let Some(lang) = path
            .extension()
            .and_then(|s| s.to_str())
            .and_then(settings::language)
        else {
            return Ok(());
        };
        inputs.entry(lang).or_default().push(
            path.strip_prefix(root)?
                .to_str()
                .ok_or("non-UTF-8 source path")?
                .to_owned(),
        );
        Ok(())
    })?;
    let supported: Vec<_> = policy_bindings()
        .into_iter()
        .map(|(lang, key, _, _)| (lang, key))
        .collect();
    let resolved = config
        .resolve(&inputs.keys().copied().collect(), &supported)
        .map_err(|err| format!("{}: {err}", root.join(settings::FILE_NAME).display()))?;
    for paths in inputs.values_mut() {
        paths.sort();
    }
    for e in ENGINES {
        let mut rows = Vec::new();
        let mut count = 0;
        for &lang in e.languages {
            let Some(paths) = inputs.get(lang) else {
                continue;
            };
            let rules = e
                .checks
                .iter()
                .map(|&(id, keys)| {
                    (
                        id,
                        keys.iter().map(|&k| resolved[lang][k].clone()).collect(),
                    )
                })
                .collect::<Rules>();
            let batch =
                (e.scan)(root, paths, lang, &rules).map_err(|err| format!("{}: {err}", e.name))?;
            for row in &batch {
                if !row["rule"]
                    .as_str()
                    .and_then(|id| id.split_once(':'))
                    .is_some_and(|(l, k)| l == lang && rules.contains_key(k))
                {
                    return Err(
                        format!("{}: unexpected rule {} for {lang}", e.name, row["rule"]).into(),
                    );
                }
            }
            rows.extend(batch);
            count += paths.len();
        }
        if count == 0 {
            continue;
        }
        if env::var_os("CONARLINT_TRACE").is_some() {
            eprintln!(
                "completed {}: {} files, {} findings",
                e.name,
                count,
                rows.len()
            );
        }
        receive(e, rows);
    }
    Ok(())
}

fn scan(root: &Path, selected: Option<&str>) -> Result<Vec<Value>> {
    let mut reports = Reports::default();
    dispatch(root, |_| Ok(()), |e, rows| reports.add(e.name, rows))?;
    Ok(reports.finish(selected))
}

fn registered_rules() -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut ids: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for e in ENGINES {
        for &lang in e.languages {
            ids.entry(e.name)
                .or_default()
                .extend(e.checks.iter().map(|(key, _)| format!("{lang}:{key}")));
        }
    }
    ids
}

fn engine_rules(root: &Path) -> Result<()> {
    dispatch(root, |_| Ok(()), |_, _| {})?;
    serde_json::to_writer(io::stdout().lock(), &registered_rules())?;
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
        [flag @ ("--coverage" | "--summarized"), tail @ ..] => {
            use coverage::Mode;
            let (mode, paths) = match (*flag, tail) {
                ("--coverage", ["--detailed", paths @ ..]) => (Mode::Detailed, paths),
                ("--coverage", _) => (Mode::Coverage, tail),
                _ => (Mode::Summarized, tail),
            };
            let path = match paths {
                [] => ".",
                [p] if !p.starts_with('-') => p,
                _ => return Err(HELP.into()),
            };
            return coverage::report(&fs::canonicalize(path)?, mode);
        }
        ["--engine-rules", path] => return engine_rules(&fs::canonicalize(path)?),
        ["--settings-reference"] => {
            serde_json::to_writer_pretty(io::stdout().lock(), &settings::reference())?;
            println!();
            return Ok(());
        }
        ["--dump-detections"] => return catalog::dump(io::BufWriter::new(io::stdout().lock())),
        ["--help" | "-h"] => {
            println!(
                "{HELP}\n--settings-reference  List project settings and their enforcing detectors.\n--dump-detections  Export the sorted detection catalog.\n--engine-rules REPOSITORY  List selected rule IDs by engine."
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
            if !registered_rules().values().any(|ids| ids.contains(*r))
                && !catalog::keys().any(|id| id == *r)
            {
                return Err(format!("unknown rule: {r}").into());
            }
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
