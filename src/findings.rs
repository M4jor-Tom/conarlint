use serde_json::Value;
use std::collections::HashSet;

type Key = (String, String, [Option<u64>; 5]);

fn key(row: &Value) -> Key {
    (
        row["path"].as_str().unwrap().into(),
        row["rule"].as_str().unwrap().into(),
        // A required file header has exactly one site per file: SonarJS uses
        // a file location; Hoonarqube uses the empty span at the start of it.
        if matches!(
            row["rule"].as_str(),
            Some("javascript:S1451" | "typescript:S1451")
        ) {
            [None; 5]
        } else {
            ["line", "startLine", "startColumn", "endLine", "endColumn"].map(|k| row[k].as_u64())
        },
    )
}

#[derive(Default)]
pub struct Reports {
    seen: HashSet<Key>,
    rows: Vec<Value>,
}
impl Reports {
    pub fn add(&mut self, engine: &str, rows: Vec<Value>) {
        let mut current = HashSet::new();
        for mut row in rows {
            let id = key(&row);
            if !self.seen.contains(&id) {
                current.insert(id);
                row["engine"] = engine.into();
                self.rows.push(row);
            }
        }
        self.seen.extend(current);
    }

    pub fn finish(mut self, selected: Option<&str>) -> Vec<Value> {
        self.rows
            .retain(|r| selected.is_none_or(|s| r["rule"] == s));
        self.rows
            .sort_by_cached_key(|r| (key(r), r["message"].as_str().unwrap().to_owned()));
        self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_higher_ranked_duplicates_disappear() {
        let row = |rule, col, msg| json!({"path":"sample.js","rule":rule,"startLine":1,"endLine":1,"startColumn":col,"endColumn":col+1,"message":msg});
        let high = vec![row("shared", 1, "high")];
        let low = vec![
            row("shared", 1, "low"),
            row("unique", 1, "distinct rule"),
            row("shared", 3, "distinct span"),
        ];
        for (first, second, winner) in [(high.clone(), low.clone(), "high"), (low, high, "low")] {
            let mut reports = Reports::default();
            reports.add("first", first);
            reports.add("second", second);
            let rows = reports.finish(None);
            assert_eq!(rows.len(), 3);
            assert!(
                rows.iter()
                    .any(|r| r["message"] == winner && r["engine"] == "first")
            );
        }
    }
}
