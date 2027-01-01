//! When two wordings are the same contract.
//!
//! The rules and the digest are version `c1` of the cycles schema:
//! <https://github.com/iMUngHee/cycles/blob/main/docs/schema.md#3-the-f-hash>.

use std::collections::BTreeSet;
use std::fmt::Write;

use serde::Serialize;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::repository::{Case, Feature};

/// The part of a promise that approval covers, without what may change freely: the title, the
/// notes, line breaks in the description and the order of expectations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Contract {
    // The fields and their order are the digest's input.
    description: String,
    expectations: Vec<Outcome>,
    scope: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Outcome {
    case: String,
    input: String,
    output: String,
}

impl Feature {
    #[must_use]
    fn contract(&self) -> Contract {
        let mut expectations: Vec<_> = self.expectations.iter().map(Outcome::new).collect();
        expectations.sort_unstable();
        Contract {
            description: prose(&self.description),
            expectations,
            scope: self.scope.iter().map(|name| prose(name)).collect(),
        }
    }
}

impl Feature {
    pub fn hash(&self) -> String {
        let bytes = serde_json::to_vec(&self.contract()).expect("strings always serialise");
        let mut digest = String::from("c1:sha256:");
        for byte in Sha256::digest(bytes) {
            write!(digest, "{byte:02x}").expect("writing to a string cannot fail");
        }
        digest
    }
}

impl Outcome {
    fn new(expectation: &Case) -> Self {
        Self {
            case: expectation.case.clone(),
            input: literal(&expectation.input),
            output: literal(&expectation.output),
        }
    }
}

/// Only these four characters fold, so that every implementation agrees on what a space is.
fn prose(text: &str) -> String {
    let composed: String = text.nfc().collect();
    composed
        .split([' ', '\t', '\n', '\r'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Spaces can be part of an outcome, so only the line breaks are unified.
fn literal(text: &str) -> String {
    let composed: String = text.nfc().collect();
    composed.replace("\r\n", "\n").replace('\r', "\n")
}
