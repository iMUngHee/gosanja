//! The names closed enumeration values are written with.

use serde::Serialize;

/// The name a closed enumeration value is written with.
#[must_use]
pub fn enum_name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}
