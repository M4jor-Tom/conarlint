//! The maintained detection catalog. Declaration order is the lossless export order.
use serde::Serialize;
use serde_json::ser::{Formatter, Serializer};
use std::io::{self, Write};

type Text = &'static str;
type Texts = &'static [Text];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Impact {
    software_quality: Text,
    severity: Text,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sonar {
    name: Text,
    severity: Text,
    status: Text,
    #[serde(skip_serializing_if = "<[Text]>::is_empty")]
    sys_tags: Texts,
    #[serde(rename = "type")]
    kind: Text,
    scope: Text,
    impacts: &'static [Impact],
    #[serde(skip_serializing_if = "<[Text]>::is_empty")]
    security_standards: Texts,
    #[serde(skip_serializing_if = "<[Text]>::is_empty")]
    required_entitlements: Texts,
}

#[derive(Serialize, Default)]
struct Work {
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    release: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pilot: Option<Text>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Detection {
    sonar: Sonar,
    research: Text,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    in_hoonarqube_catalog: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<Work>,
}

include!("rows.rs");

// The original format has one row per line and spaces after nested commas/colons.
struct Spaced;
impl Formatter for Spaced {
    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        self.begin_array_value(w, first)
    }
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> io::Result<()> {
        w.write_all(b": ")
    }
}

pub fn dump(mut out: impl Write) -> crate::Result<()> {
    writeln!(out, "{{")?;
    for (i, (key, row)) in ROWS.iter().enumerate() {
        write!(out, "  {}: ", serde_json::to_string(key)?)?;
        row.serialize(&mut Serializer::with_formatter(&mut out, Spaced))?;
        writeln!(out, "{}", if i + 1 == ROWS.len() { "" } else { "," })?;
    }
    writeln!(out, "}}")?;
    Ok(())
}

#[test]
fn keys_are_unique_and_already_sorted() {
    assert!(ROWS.windows(2).all(|w| w[0].0 < w[1].0));
}
