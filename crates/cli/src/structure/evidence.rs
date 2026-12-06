use std::collections::BTreeSet;

use gosanja_schema::position::Site;
use gosanja_schema::snapshot::{GapKind, Layer};
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct Direction<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub scope: &'static str,
}

impl Direction<'_> {
    pub fn includes(&self, names: &BTreeSet<&str>) -> bool {
        names.contains(self.from) || names.contains(self.to)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Location<'a> {
    pub file: &'a str,
    pub line: u64,
}

impl<'a> From<&'a Site> for Location<'a> {
    fn from(site: &'a Site) -> Self {
        Self::source(site.file(), site.range().start().0)
    }
}

impl<'a> Location<'a> {
    pub fn source(file: &'a str, zero_based_line: u32) -> Self {
        Self {
            file,
            line: u64::from(zero_based_line) + 1,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Notice<'a> {
    pub reason: &'a str,
    #[serde(rename = "scope-id", skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<GapKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurrences: Option<u64>,
    pub groups: Vec<&'a str>,
    #[serde(skip)]
    pub held: bool,
    #[serde(skip)]
    pub record: Option<(&'static str, usize)>,
}
