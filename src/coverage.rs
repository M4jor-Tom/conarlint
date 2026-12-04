use crate::{Result, catalog, dispatch, registered_rules, settings, visit_files};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::Path,
};

// Catalog applicability is broader than the extensions accepted for analysis.
// Don't infer path-specific profiles (e.g. GitHub Actions) from a suffix alone.
fn catalog_language(ext: &str) -> Option<&str> {
    Some(match ext {
        "pyi" | "pyw" => "python",
        "rs" => "rust",
        "sh" | "bash" => "shell",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "C" => "cpp",
        "htm" | "html" => "web",
        "kt" | "kts" => "kotlin",
        "rb" => "ruby",
        "yml" => "yaml",
        "tf" => "terraform",
        "ps1" | "psm1" | "psd1" => "powershell",
        "vb" => "vbnet",
        "txt" => "text",
        "R" => "r",
        "c" | "cs" | "css" | "dart" | "go" | "groovy" | "ipynb" | "java" | "json" | "php" | "r"
        | "scala" | "swift" | "xml" | "yaml" | "abap" => ext,
        _ => return settings::language(ext),
    })
}

#[derive(Deserialize)]
struct Annex {
    #[serde(rename = "repoAliases")]
    aliases: BTreeMap<String, String>,
}

impl Annex {
    fn language<'a>(&'a self, repo: &'a str) -> &'a str {
        self.aliases.get(repo).map_or(repo, String::as_str)
    }
}

#[derive(PartialEq)]
pub enum Mode {
    Coverage,
    Detailed,
    Summarized,
}

pub fn report(root: &Path, mode: Mode) -> Result<()> {
    let mut extensions = BTreeSet::new();
    let record = |path: &Path| {
        extensions.insert(path.extension().unwrap_or_default().to_owned());
        Ok(())
    };
    let mut failed = BTreeMap::new();
    if mode == Mode::Summarized {
        dispatch(root, record, |_, rows| {
            for row in rows {
                let path = Path::new(row["path"].as_str().unwrap());
                failed
                    .entry(path.extension().unwrap_or_default().to_owned())
                    .or_insert_with(BTreeSet::new)
                    .insert(row["rule"].as_str().unwrap().to_owned());
            }
        })?;
    } else {
        visit_files(root, &settings::Config::load(root)?, record)?;
    }

    let annex: Annex = toml::from_str(include_str!("../docs/annex.toml"))?;
    let mut by_language = BTreeMap::new();
    for key in catalog::keys() {
        let (repo, _) = key.split_once(':').expect("qualified catalog key");
        by_language
            .entry(annex.language(repo))
            .or_insert_with(Vec::new)
            .push(key);
    }
    let mut providers = BTreeMap::new();
    for (engine, keys) in registered_rules() {
        for key in keys {
            providers.entry(key).or_insert_with(Vec::new).push(engine);
        }
    }

    let mut out = io::BufWriter::new(io::stdout().lock());
    let heading = if mode == Mode::Summarized {
        "PASSING/RAN/CATALOG"
    } else {
        "SUPPORTED/CATALOG"
    };
    writeln!(out, "EXTENSION  {heading}")?;
    for ext in extensions {
        let suffix = ext.to_str().unwrap_or("");
        let label = if ext.is_empty() {
            "(none)".to_owned()
        } else if !suffix.is_empty()
            && suffix
                .chars()
                .all(|c| !c.is_control() && !c.is_whitespace())
        {
            format!(".{suffix}")
        } else {
            format!(".{ext:?}")
        };
        let keys = catalog_language(suffix)
            .and_then(|lang| by_language.get(annex.language(lang)))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let accepts = settings::language(suffix).is_some();
        let engines = |key: &str| providers.get(key).filter(|_| accepts);
        let supported = keys.iter().copied().filter(|key| engines(key).is_some());
        write!(out, "{label}  ")?;
        if mode == Mode::Summarized {
            // Successful dispatch ran every registered check for every accepted suffix.
            let failures = failed.get(&ext);
            let passing = supported
                .clone()
                .filter(|key| failures.is_none_or(|ids| !ids.contains(*key)))
                .count();
            write!(out, "{passing}/")?;
        }
        writeln!(out, "{}/{}", supported.count(), keys.len())?;
        if mode == Mode::Detailed {
            for &key in keys {
                let status = engines(key).map_or_else(|| "unsupported".to_owned(), |v| v.join(","));
                writeln!(out, "  {key}  {status}")?;
            }
        }
    }
    out.flush()?;
    Ok(())
}
