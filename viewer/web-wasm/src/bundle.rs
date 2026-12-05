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

    pub fn read(&self, bytes: &[u8]) -> Result<BundleArchive, JsValue> {
        self.0
            .read(bytes)
            .map(BundleArchive)
            .map_err(|error| archive_problem(error.to_string()).into())
    }
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct BundleArchive(Archive);

#[wasm_bindgen]
impl BundleArchive {
    pub fn member(&self, name: &str) -> Result<Option<Ts<Member>>, JsValue> {
        self.0
            .get(name)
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
            .map_err(|error| archive_problem(error.to_string()).into())
    }
}
