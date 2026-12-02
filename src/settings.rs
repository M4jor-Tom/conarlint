use ignore::overrides::{Override, OverrideBuilder};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

pub const FILE_NAME: &str = "conarlint.toml";
const ISSUE_URL: &str = "https://github.com/M4jor-Tom/conarlint/issues/new";
pub const LANGUAGES: &[&str] = &["python", "javascript", "typescript"];

pub fn language(ext: &str) -> Option<&'static str> {
    match ext {
        "py" => Some("python"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "ts" | "tsx" | "mts" | "cts" => Some("typescript"),
        _ => None,
    }
}

#[derive(Copy, Clone)]
enum Domain {
    Maximum(i32),
    Choice(&'static str, &'static [&'static str]),
    Boolean(bool),
}

impl Domain {
    fn default_value(self) -> serde_json::Value {
        match self {
            Self::Maximum(n) => n.into(),
            Self::Boolean(b) => b.into(),
            Self::Choice(s, _) => s.into(),
        }
    }
}

struct Definition {
    key: &'static str,
    measurement: &'static str,
    domain: Domain,
    languages: &'static [&'static str],
}

const DEFINITIONS: &[Definition] = &[
    Definition {
        key: "maxCognitiveComplexity",
        measurement: "cognitive complexity points per function",
        domain: Domain::Maximum(15),
        languages: LANGUAGES,
    },
    Definition {
        key: "maxFileBytes",
        measurement: "source bytes including line endings",
        domain: Domain::Maximum(1_048_576),
        languages: LANGUAGES,
    },
    Definition {
        key: "maxFileLines",
        measurement: "physical source lines including blanks and comments; CR, LF and CRLF each end one line, with no extra line after a final terminator",
        domain: Domain::Maximum(500),
        languages: LANGUAGES,
    },
    Definition {
        key: "maxFunctionLines",
        measurement: "physical lines from the function declaration through body end, inclusive, excluding preceding decorators",
        domain: Domain::Maximum(75),
        languages: LANGUAGES,
    },
    Definition {
        key: "maxLineColumns",
        measurement: "Unicode scalar values per physical line excluding its terminator; a tab counts as one column",
        domain: Domain::Maximum(120),
        languages: LANGUAGES,
    },
    Definition {
        key: "maxReturnsOrYields",
        measurement: "return and yield statements per function",
        domain: Domain::Maximum(3),
        languages: &["python"],
    },
    Definition {
        key: "maxStatementsPerLine",
        measurement: "statement starts on one physical line",
        domain: Domain::Maximum(1),
        languages: &["python"],
    },
    Definition {
        key: "controlBodyBraces",
        measurement: "when control statement bodies require braces",
        domain: Domain::Choice("all", &["all", "multi", "multi-line", "multi-or-nest"]),
        languages: &["javascript", "typescript"],
    },
    Definition {
        key: "consistentBranchBraces",
        measurement: "require consistent braces across an if/else chain",
        domain: Domain::Boolean(false),
        languages: &["javascript", "typescript"],
    },
];

pub fn reference() -> serde_json::Value {
    use serde_json::json;
    let mut reference = json!({});
    for def in DEFINITIONS {
        let (kind, allowed) = match def.domain {
            Domain::Maximum(_) => ("integer", json!({"min": 1, "max": i32::MAX})),
            Domain::Boolean(_) => ("boolean", json!([false, true])),
            Domain::Choice(_, choices) => ("string", json!(choices)),
        };
        reference[def.key] = json!({"measurement": def.measurement, "type": kind,
            "default": def.domain.default_value(), "allowed": allowed,
            "applicableLanguages": def.languages, "bindings": []});
    }
    for (lang, key, engine, rule) in crate::policy_bindings() {
        reference[key]["bindings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"language": lang, "engine": engine, "rule": format!("{lang}:{rule}")}));
    }
    reference
}

type Values = BTreeMap<&'static str, serde_json::Value>;
pub type Resolved = BTreeMap<&'static str, Values>;

#[derive(Default, Debug)]
pub struct Config {
    ignore: Vec<String>,
    project: Values,
    languages: BTreeMap<String, Values>,
}

fn table<'a>(name: &str, value: &'a toml::Value) -> Result<&'a toml::Table, String> {
    value
        .as_table()
        .ok_or_else(|| format!("expected a table at {name}"))
}

fn setting(key: &str, value: &toml::Value) -> Result<(&'static str, serde_json::Value), String> {
    let def = DEFINITIONS
        .iter()
        .find(|def| def.key == key)
        .ok_or_else(|| format!("unknown setting {key}"))?;
    let invalid = |domain: &str| format!("{key} ({}) must be {domain}", def.measurement);
    let value = match def.domain {
        Domain::Maximum(_) => value
            .as_integer()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|&n| n >= 1)
            .ok_or_else(|| invalid("an integer in 1..=2147483647"))?
            .into(),
        Domain::Boolean(_) => value.as_bool().ok_or_else(|| invalid("a boolean"))?.into(),
        Domain::Choice(_, choices) => value
            .as_str()
            .filter(|s| choices.contains(s))
            .ok_or_else(|| invalid(&format!("one of {}", choices.join(", "))))?
            .into(),
    };
    Ok((def.key, value))
}

impl Config {
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(FILE_NAME);
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && fs::symlink_metadata(&path)
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound) =>
            {
                Ok(Self::default())
            }
            Err(e) => Err(e.to_string()),
        }
        .map_err(|e| format!("{}: {e}", path.display()))
    }

    fn parse(text: &str) -> Result<Self, String> {
        let doc = text.parse::<toml::Table>().map_err(|e| e.to_string())?;
        let mut cfg = Self::default();
        for (scope, value) in doc {
            if scope == "ignore" {
                let entries: Vec<BTreeMap<String, String>> =
                    value.try_into().map_err(|e| format!("ignore.path: {e}"))?;
                for mut entry in entries {
                    cfg.ignore
                        .push(entry.remove("path").ok_or("missing ignore.path")?);
                    if let Some(key) = entry.keys().next() {
                        return Err(format!("unexpected key ignore.{key}"));
                    }
                }
                continue;
            }
            if scope != "settings" {
                return Err(format!("unexpected key {scope}"));
            }
            for (key, value) in table(&scope, &value)? {
                if key != "languages" {
                    let (key, n) = setting(key, value)?;
                    cfg.project.insert(key, n);
                    continue;
                }
                for (lang, value) in table(key, value)? {
                    if !LANGUAGES.contains(&lang.as_str()) {
                        return Err(format!("unknown language {lang}"));
                    }
                    let values = table(lang, value)?
                        .iter()
                        .map(|(k, v)| setting(k, v))
                        .collect::<Result<_, _>>()?;
                    cfg.languages.insert(lang.clone(), values);
                }
            }
        }
        Ok(cfg)
    }

    pub fn path_overrides(&self, root: &Path) -> Result<Override, String> {
        let mut builder = OverrideBuilder::new(root);
        for pattern in &self.ignore {
            let path = pattern.strip_prefix("./").unwrap_or(pattern);
            if path.trim().is_empty() || path.starts_with('/') || path.split('/').any(|p| p == "..")
            {
                return Err(format!(
                    "ignore.path must be a nonempty root-relative glob: {pattern:?}"
                ));
            }
            // Overrides use ! for exclusion and / for anchoring even a bare filename.
            builder
                .add(&format!("!/{path}"))
                .map_err(|e| format!("ignore.path: {e}"))?;
        }
        builder.build().map_err(|e| format!("ignore.path: {e}"))
    }

    pub fn resolve(
        &self,
        discovered: &BTreeSet<&str>,
        supported: &[(&str, &str)],
    ) -> Result<Resolved, String> {
        let mut resolved = Resolved::new();
        for &lang in LANGUAGES {
            let values = resolved.entry(lang).or_default();
            for def in DEFINITIONS {
                let direct = self
                    .languages
                    .get(lang)
                    .and_then(|values| values.get(def.key));
                let inherited = self
                    .project
                    .get(def.key)
                    .filter(|_| def.languages.contains(&lang));
                let value = direct
                    .or(inherited)
                    .cloned()
                    .unwrap_or_else(|| def.domain.default_value());
                if (direct.is_some() || (inherited.is_some() && discovered.contains(lang)))
                    && !supported.contains(&(lang, def.key))
                {
                    return Err(format!(
                        "no supported {lang} detector can enforce {} = {value}.\nRequest this detection: {ISSUE_URL}",
                        def.key
                    ));
                }
                if def.languages.contains(&lang) {
                    values.insert(def.key, value);
                }
            }
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_resolve_by_key_not_order() {
        let project = "[settings]\nmaxFileLines = 501\nmaxCognitiveComplexity = 18\n";
        let reverse = "[settings]\nmaxCognitiveComplexity = 18\nmaxFileLines = 501\n";
        let ts = "[settings.languages.typescript]\nmaxCognitiveComplexity = 20\n";
        let supported = [
            ("python", "maxFileLines"),
            ("typescript", "maxFileLines"),
            ("python", "maxCognitiveComplexity"),
            ("typescript", "maxCognitiveComplexity"),
        ];
        let resolve = |text: String| {
            Config::parse(&text)
                .unwrap()
                .resolve(&["python", "typescript"].into(), &supported)
                .unwrap()
        };
        let result = resolve(format!("{project}{ts}"));
        assert_eq!(result, resolve(format!("{ts}{reverse}")));
        assert_eq!(result["typescript"]["maxFileLines"], 501);
        assert_eq!(result["typescript"]["maxCognitiveComplexity"], 20);
        assert_eq!(result["python"]["maxCognitiveComplexity"], 18);
        assert_eq!(result["python"]["maxFunctionLines"], 75);
    }

    #[test]
    fn settings_validate_declarations_not_implicit_defaults() {
        let none = BTreeSet::new();
        let py = BTreeSet::from(["python"]);
        let supported = [("python", "maxLineColumns")];
        let defaults = Config::parse("").unwrap().resolve(&py, &[]).unwrap();
        assert_eq!(defaults["typescript"]["maxCognitiveComplexity"], 15);
        assert_eq!(defaults["javascript"]["maxFileBytes"], 1_048_576);
        assert_eq!(defaults["python"]["maxFileLines"], 500);
        let project = Config::parse("[settings]\nmaxLineColumns=120").unwrap();
        assert_eq!(project.resolve(&py, &supported).unwrap(), defaults);
        assert_eq!(project.resolve(&none, &[]).unwrap(), defaults);
        let mixed = BTreeSet::from(["python", "typescript"]);
        let error = project.resolve(&mixed, &supported).unwrap_err();
        for part in ["typescript", "maxLineColumns = 120", ISSUE_URL] {
            assert!(error.contains(part), "{error}");
        }
        let direct = Config::parse("[settings.languages.typescript]\nmaxLineColumns=120").unwrap();
        assert_eq!(direct.resolve(&none, &supported).unwrap_err(), error);
    }

    #[test]
    fn settings_reject_invalid_toml_scopes_types_and_ranges() {
        for (text, context) in [
            ("[settings", "line"),
            ("[engines]", "engines"),
            ("settings=1", "settings"),
            ("[settings.languages.ruby]", "ruby"),
            ("[settings]\ncontrolBodyBraces = true", "controlBodyBraces"),
            (
                "[settings]\ncontrolBodyBraces = 'never'",
                "controlBodyBraces",
            ),
            (
                "[settings]\nconsistentBranchBraces = 'true'",
                "consistentBranchBraces",
            ),
            ("[settings.unknown]", "unknown"),
            ("[settings]\nlanguages=[]", "languages"),
            ("[settings.languages]\npython=[]", "python"),
            (
                "[settings.languages.python]\nmaxFileLines='1'",
                "maxFileLines",
            ),
            ("[settings]\nmaxFileLines=5\nmaxFileLines=6", "maxFileLines"),
            (
                "[settings.languages.python]\n[settings.languages.python]",
                "python",
            ),
        ] {
            let error = Config::parse(text).unwrap_err();
            assert!(
                error.contains(context) && !error.contains(ISSUE_URL),
                "{error}"
            );
        }
        for def in DEFINITIONS
            .iter()
            .filter(|d| matches!(d.domain, Domain::Maximum(_)))
        {
            for bad in ["true", "'2'", "1.5", "[]", "{}", "0", "-1", "2147483648"] {
                let error = Config::parse(&format!("[settings]\n{}={bad}", def.key)).unwrap_err();
                assert!(
                    error.contains(def.key) && !error.contains(ISSUE_URL),
                    "{error}"
                );
            }
            for valid in [1, i32::MAX] {
                let cfg = Config::parse(&format!("[settings]\n{}={valid}", def.key)).unwrap();
                assert_eq!(
                    cfg.resolve(&BTreeSet::new(), &[]).unwrap()[def.languages[0]][def.key],
                    valid
                );
            }
        }
    }
}
