use std::collections::BTreeSet;
use std::fmt;
use std::fs;

use serde::de::{Deserialize, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};

use super::support::repository;

/// JSON of which no object names a key twice. A reader keeps only the last one, silently.
#[derive(Debug)]
struct DistinctKeys;

impl<'de> Deserialize<'de> for DistinctKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for DistinctKeys {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E: Error>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E: Error>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E: Error>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E: Error>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            map.next_value::<Self>()?;
            if let Some(key) = seen.replace(key) {
                return Err(A::Error::custom(format!("the key `{key}` is there twice")));
            }
        }
        Ok(self)
    }
}

#[test]
fn no_schema_names_a_key_twice() {
    let twice = r#"{"a":[{"b":1,"b":null}]}"#;
    serde_json::from_str::<IgnoredAny>(twice).expect("JSON");
    serde_json::from_str::<DistinctKeys>(twice).expect_err("a repeated key");
    for entry in fs::read_dir(repository().join("spec/schema")).expect("spec/schema exists") {
        let path = entry.expect("readable directory entry").path();
        let text = fs::read_to_string(&path).expect("schema file is readable");
        if let Err(error) = serde_json::from_str::<DistinctKeys>(&text) {
            panic!("{}: {error}", path.display());
        }
    }
}
