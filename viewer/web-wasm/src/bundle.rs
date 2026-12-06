use std::cell::Cell;

use gosanja_schema::bundle::{
    BUNDLE_NAME, ComparisonArchive, Entry, STRUCTURE_NAME, SnapshotBundleProfile, is_source_name,
};
use gosanja_viewer_model::bundle::{Archive, Directory, read_end};
use serde::Serialize;
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::*;

use crate::dto::{DisplayMessage as M, Problem};

pub(crate) fn archive_problem(error: impl Into<String>) -> Problem {
    Problem::new("bundle", M::InvalidRequest).with_diagnostic(error)
}

#[derive(Debug, Serialize, Tsify)]
pub struct Original {
    pub name: String,
    pub size: u32,
}

#[derive(Debug, Serialize, Tsify)]
pub struct Originals {
    pub files: Vec<Original>,
}

#[derive(Debug, Serialize, Tsify)]
pub struct Member {
    offset: u32,
    header_size: u32,
    size: u32,
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct BundleDirectory(Directory);

#[wasm_bindgen]
impl BundleDirectory {
    #[wasm_bindgen(constructor)]
    pub fn new(length: u32, bytes: &[u8]) -> Result<Self, JsValue> {
        read_end(u64::from(length), bytes)
            .map(Self)
            .map_err(|error| archive_problem(error.to_string()).into())
    }

    #[must_use]
    pub fn offset(&self) -> u32 {
        self.0.offset
    }

    #[must_use]
    pub fn size(&self) -> u32 {
        self.0.size
    }

    pub fn read_comparison(&self, bytes: &[u8]) -> Result<ComparisonBundleArchive, JsValue> {
        self.0
            .read_comparison(bytes)
            .map(ComparisonBundleArchive)
            .map_err(|error| archive_problem(error.to_string()).into())
    }

    pub fn read(&self, bytes: &[u8]) -> Result<BundleArchive, JsValue> {
        self.0
            .read(bytes)
            .map(|archive| BundleArchive(archive, Cell::new(None)))
            .map_err(|error| archive_problem(error.to_string()).into())
    }
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct BundleArchive(Archive, Cell<Option<SnapshotBundleProfile>>);

#[wasm_bindgen]
impl BundleArchive {
    pub fn member(&self, name: &str) -> Result<Option<Ts<Member>>, JsValue> {
        describe_member(self.0.get(name))
    }

    pub fn source_names(&self) -> Vec<String> {
        self.0
            .entries()
            .iter()
            .filter(|entry| entry.name().starts_with("source-"))
            .map(|entry| entry.name().to_owned())
            .collect()
    }

    pub fn check_header(&self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let entry = self
            .0
            .get(name)
            .ok_or_else(|| archive_problem("missing bundle member"))?;
        entry
            .check_header(bytes)
            .map_err(|error| archive_problem(error.to_string()).into())
    }

    pub fn check_body(&self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let entry = self
            .0
            .get(name)
            .ok_or_else(|| archive_problem("missing bundle member"))?;
        entry
            .check_body(bytes)
            .map_err(|error| JsValue::from(archive_problem(error.to_string())))?;
        let problem = |error: gosanja_schema::bundle::Invalid| {
            JsValue::from(archive_problem(error.to_string()))
        };
        if name == BUNDLE_NAME {
            self.1
                .set(Some(SnapshotBundleProfile::read(bytes).map_err(problem)?));
        } else if let Some(profile) = self.1.get() {
            if name == "manifest.json" {
                profile.check_manifest(bytes).map_err(problem)?;
            } else if name == STRUCTURE_NAME {
                profile.check_structure(bytes).map_err(problem)?;
            }
        }
        Ok(())
    }
}

/// Admitted layout for the ordered comparison profile.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ComparisonBundleArchive(ComparisonArchive);

#[wasm_bindgen]
impl ComparisonBundleArchive {
    pub fn member(&self, name: &str) -> Result<Option<Ts<Member>>, JsValue> {
        describe_member(self.entry(name))
    }

    pub fn source_names(&self) -> Vec<String> {
        self.0
            .entries()
            .iter()
            .filter(|entry| is_source_name(entry.name()))
            .map(|entry| entry.name().to_owned())
            .collect()
    }

    pub fn check_header(&self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.entry(name)
            .ok_or_else(|| archive_problem("missing comparison bundle member"))?
            .check_header(bytes)
            .map_err(|error| archive_problem(error.to_string()).into())
    }

    pub fn check_body(&self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.entry(name)
            .ok_or_else(|| archive_problem("missing comparison bundle member"))?
            .check_body(bytes)
            .map_err(|error| archive_problem(error.to_string()).into())
    }
}

impl ComparisonBundleArchive {
    fn entry(&self, name: &str) -> Option<&Entry> {
        let entries = self.0.entries();
        let index = entries
            .binary_search_by(|entry| entry.name().cmp(name))
            .ok()?;
        entries.get(index)
    }
}

fn describe_member(entry: Option<&Entry>) -> Result<Option<Ts<Member>>, JsValue> {
    entry
        .map(|entry| {
            Member {
                offset: entry.offset(),
                header_size: entry.header_size(),
                size: entry.size(),
            }
            .into_ts()
        })
        .transpose()
        .map_err(|error| archive_problem(error.to_string()).into())
}
