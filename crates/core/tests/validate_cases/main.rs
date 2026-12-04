//! The validator and the snapshot reader, one fault at a time: each snapshot here differs
//! from a valid one in exactly one way, and the test names the diagnostic that way must
//! produce.

mod admission;
mod compatibility;
mod declarations;
mod gaps;
mod integrity;
mod sources;
mod syntax;

#[path = "../build/validate.rs"]
mod build_facts;
#[path = "../support/validation.rs"]
mod fixture;
#[path = "../support/mod.rs"]
mod support;
#[path = "../tokens/validate.rs"]
mod tokens;
