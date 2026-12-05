//! Checks lint override attributes in authored workspace files.

use quote::ToTokens as _;
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    io::ErrorKind,
    path::Path,
    process::{Command, ExitCode},
};
use syn::{
    AttrStyle, Attribute, Expr, Item, ItemMod, Lit, Meta, Token,
    punctuated::Punctuated,
    spanned::Spanned,
    visit::{self, Visit},
};

struct Check<'a> {
    path: &'a str,
    passed: bool,
}

impl Check<'_> {
    fn report(&mut self, meta: &Meta, message: &str) {
        let at = meta.span().start();
        eprintln!("{}:{}:{}: {message}", self.path, at.line, at.column + 1);
        self.passed = false;
    }

    fn check(&mut self, meta: &Meta) {
        let path = meta.path();
        if path.is_ident("allow") {
            self.report(meta, "use #[expect] with a reason instead of #[allow]");
            return;
        }
        if !path.is_ident("cfg_attr") && !path.is_ident("expect") {
            return;
        }
        let Meta::List(list) = meta else {
            self.report(meta, "expected a list of attribute arguments");
            return;
        };
        let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
            self.report(meta, "could not parse attribute arguments");
            return;
        };
        if path.is_ident("cfg_attr") {
            for child in args.iter().skip(1) {
                self.check(child);
            }
        } else if !args.iter().any(|arg| {
            matches!(
                arg,
                Meta::NameValue(value) if value.path.is_ident("reason")
                    && matches!(&value.value, Expr::Lit(lit)
                        if matches!(&lit.lit, Lit::Str(reason) if !reason.value().trim().is_empty()))
            )
        }) {
            self.report(meta, "#[expect] needs a nonempty reason");
        }
    }
}

// Keep the wasm-bindgen-generated float comparison exception inside its enum-only module.
fn map_enums(module: &ItemMod) -> Option<&[Item]> {
    let (_, items) = module.content.as_ref()?;
    let [Item::Use(prelude), Item::Enum(selection), Item::Enum(theme)] = items.as_slice() else {
        return None;
    };
    if prelude.tree.to_token_stream().to_string() != "wasm_bindgen :: prelude :: *" {
        return None;
    }
    for (item, name) in [(selection, "MapSelection"), (theme, "MapTheme")] {
        if item.ident != name
            || !item
                .attrs
                .iter()
                .any(|attr| attr.path().is_ident("wasm_bindgen"))
            || !item.variants.iter().all(|variant| {
                matches!(variant.fields, syn::Fields::Unit) && variant.discriminant.is_none()
            })
        {
            return None;
        }
    }
    Some(items)
}

fn map_allow(attr: &Attribute) -> bool {
    matches!(attr.style, AttrStyle::Inner(_))
        && matches!(&attr.meta, Meta::List(list) if list.path.is_ident("allow")
            && list.tokens.to_string()
                == r#"clippy :: float_cmp , reason = "wasm-bindgen checks numeric enum discriminants in the JavaScript ABI""#)
}

impl<'ast> Visit<'ast> for Check<'_> {
    fn visit_item_mod(&mut self, i: &'ast ItemMod) {
        if self.path == "viewer/map-wasm/src/lib.rs"
            && i.ident == "values"
            && let Some(items) = map_enums(i)
        {
            let mut exception_seen = false;
            for attr in &i.attrs {
                if !exception_seen && map_allow(attr) {
                    exception_seen = true;
                } else {
                    self.visit_attribute(attr);
                }
            }
            for item in items {
                self.visit_item(item);
            }
        } else {
            visit::visit_item_mod(self, i);
        }
    }

    fn visit_attribute(&mut self, i: &'ast Attribute) {
        self.check(&i.meta);
        visit::visit_attribute(self, i);
    }
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "crates/",
            "adapters/rust/",
            "viewer/",
        ])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let paths: BTreeSet<_> = std::str::from_utf8(&output.stdout)?
        .split_terminator('\0')
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
                && !path.starts_with("adapters/rust/analyser/vendor/")
        })
        .collect();

    let mut passed = true;
    let mut count = 0;
    for path in paths {
        let contents = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(format!("{path}: {err}").into()),
        };
        let file = syn::parse_file(&contents).map_err(|err| format!("{path}: {err}"))?;
        let mut check = Check { path, passed: true };
        check.visit_file(&file);
        passed &= check.passed;
        count += 1;
    }
    println!("Authored Rust lint attributes checked in {count} files");
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passes_at(source: &str, path: &str) -> bool {
        let mut check = Check { path, passed: true };
        check.visit_file(&syn::parse_file(source).unwrap());
        check.passed
    }

    fn passes(source: &str) -> bool {
        passes_at(source, "probe.rs")
    }

    #[test]
    fn map_exception_cannot_cover_handwritten_code() {
        let input = r#"
            mod values {
                #![allow(clippy::float_cmp, reason = "wasm-bindgen checks numeric enum discriminants in the JavaScript ABI")]
                use wasm_bindgen::prelude::*;
                #[wasm_bindgen]
                pub enum MapSelection { None }
                #[wasm_bindgen]
                pub enum MapTheme { Dark }
            }
        "#;
        let map_path = "viewer/map-wasm/src/lib.rs";
        assert!(passes_at(input, map_path));
        assert!(!passes(input));
        let handwritten = input.replace(
            "use wasm_bindgen::prelude::*;",
            "use wasm_bindgen::prelude::*; fn equal(a: f64, b: f64) -> bool { a == b }",
        );
        assert!(!passes_at(&handwritten, map_path));
        let extra = input.replace("#[wasm_bindgen]", "#[wasm_bindgen] #[allow(dead_code)]");
        assert!(!passes_at(&extra, map_path));
    }

    #[test]
    fn checks_inner_outer_and_nested_overrides() {
        for source in [
            "#![allow(dead_code, reason = \"test\")]",
            "mod nested { #![allow(dead_code, reason = \"test\")] }",
            "#[allow(dead_code, reason = \"test\")] fn item() {}",
            "#[cfg_attr(any(), cfg_attr(all(), allow(dead_code)))] fn item() {}",
            "#[expect(dead_code)] fn item() {}",
            "#[expect(dead_code, reason = \" \")] fn item() {}",
        ] {
            assert!(!passes(source), "{source}");
        }
    }

    #[test]
    fn accepts_reasoned_expectations_and_ignores_source_strings() {
        for source in [
            "#![expect(dead_code, reason = \"test\")]",
            "#[cfg_attr(all(), expect(dead_code, reason = \"test\"))] fn item() {}",
            "const FIXTURE: &str = \"#![allow(dead_code)]\";",
        ] {
            assert!(passes(source), "{source}");
        }
    }
}
