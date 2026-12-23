//! The written arguments of the standard library's macros whose grammar is known here.

use std::collections::BTreeMap;

use gosanja_schema::position::Range;
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Expr, Ident, Pat, Token};

use super::convert;
use super::position::{Lines, range};

/// How a macro reads its arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grammar {
    /// Expressions, any of them after `name =`, as the format macros take them.
    List,
    /// The list or `element; count` form of `vec!`.
    Elements,
    /// `matches!`: an expression, a pattern and an optional guard.
    Matches,
}

/// A written argument.
enum Argument {
    Expr(Expr),
    Pattern(Pat),
}

/// Where one file names a macro of the standard library that is read.
#[derive(Debug, Default)]
pub struct StdMacros {
    /// Name token -> the macro's grammar, where all its occurrences agree on one.
    names: BTreeMap<Range, Grammar>,
}

impl StdMacros {
    pub fn of(index: &scip::types::Index, file: &str, lines: &Lines<'_>) -> Self {
        let mut names: BTreeMap<_, Option<_>> = BTreeMap::new();
        for document in index.documents.iter().filter(|d| d.relative_path == file) {
            let Ok(encoding) = document.position_encoding.enum_value() else {
                continue;
            };
            for occurrence in &document.occurrences {
                let Some((token, _)) = convert(occurrence, |r| lines.scip_range(r, encoding))
                else {
                    continue;
                };
                let grammar = grammar(&occurrence.symbol);
                names
                    .entry(token)
                    .and_modify(|known| {
                        if *known != grammar {
                            *known = None;
                        }
                    })
                    .or_insert(grammar);
            }
        }
        Self {
            names: names
                .into_iter()
                .filter_map(|(token, grammar)| Some((token, grammar?)))
                .collect(),
        }
    }

    /// Visits the arguments of an invocation in source order, and nothing when the index does
    /// not name a macro that is read here or the tokens do not follow its grammar.
    pub fn visit_arguments(&self, mac: &syn::Macro, visitor: &mut impl for<'a> Visit<'a>) {
        for argument in self.arguments(mac).unwrap_or_default() {
            match argument {
                Argument::Expr(expr) => visitor.visit_expr(&expr),
                Argument::Pattern(pat) => visitor.visit_pat(&pat),
            }
        }
    }

    fn arguments(&self, mac: &syn::Macro) -> Option<Vec<Argument>> {
        let name = range(mac.path.segments.last()?.ident.span());
        let parser = match self.names.get(&name)? {
            Grammar::List => list,
            Grammar::Elements => elements,
            Grammar::Matches => matches,
        };
        mac.parse_body_with(parser).ok()
    }
}

/// The grammar of the macro a symbol names. The version tells the toolchain's own library from
/// a package of the same name.
fn grammar(symbol: &str) -> Option<Grammar> {
    let rest = symbol.strip_prefix("rust-analyzer cargo ")?;
    let (package, rest) = rest.split_once(' ')?;
    let (version, path) = rest.split_once(' ')?;
    if !matches!(package, "alloc" | "core" | "std")
        || version.strip_prefix("https://github.com/rust-lang/rust/library/") != Some(package)
    {
        return None;
    }
    let path = path.strip_prefix("lib/macros/")?;
    match path.strip_prefix("builtin/").unwrap_or(path) {
        "assert!" | "assert_eq!" | "assert_ne!" | "debug_assert!" | "debug_assert_eq!"
        | "debug_assert_ne!" | "eprint!" | "eprintln!" | "format!" | "format_args!" | "panic!"
        | "print!" | "println!" | "todo!" | "unimplemented!" | "unreachable!" | "write!"
        | "writeln!" => Some(Grammar::List),
        "vec!" => Some(Grammar::Elements),
        "matches!" => Some(Grammar::Matches),
        _ => None,
    }
}

struct Named(Expr);

impl Parse for Named {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(Ident::peek_any) && input.peek2(Token![=]) && !input.peek2(Token![==]) {
            input.call(Ident::parse_any)?;
            input.parse::<Token![=]>()?;
        }
        input.parse().map(Self)
    }
}

fn list(input: ParseStream<'_>) -> syn::Result<Vec<Argument>> {
    let arguments = Punctuated::<Named, Token![,]>::parse_terminated(input)?;
    Ok(arguments
        .into_iter()
        .map(|Named(value)| Argument::Expr(value))
        .collect())
}

fn elements(input: ParseStream<'_>) -> syn::Result<Vec<Argument>> {
    let mut found = Vec::new();
    while !input.is_empty() {
        found.push(Argument::Expr(input.parse()?));
        if found.len() == 1 && input.peek(Token![;]) {
            input.parse::<Token![;]>()?;
            found.push(Argument::Expr(input.parse()?));
            break;
        }
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
    }
    Ok(found)
}

fn matches(input: ParseStream<'_>) -> syn::Result<Vec<Argument>> {
    let mut found = vec![Argument::Expr(input.parse()?)];
    input.parse::<Token![,]>()?;
    found.push(Argument::Pattern(Pat::parse_multi_with_leading_vert(
        input,
    )?));
    if input.peek(Token![if]) {
        input.parse::<Token![if]>()?;
        found.push(Argument::Expr(input.parse()?));
    }
    input.parse::<Option<Token![,]>>()?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTS: [&str; 18] = [
        "assert",
        "assert_eq",
        "assert_ne",
        "debug_assert",
        "debug_assert_eq",
        "debug_assert_ne",
        "eprint",
        "eprintln",
        "format",
        "format_args",
        "panic",
        "print",
        "println",
        "todo",
        "unimplemented",
        "unreachable",
        "write",
        "writeln",
    ];

    fn symbol(package: &str, version: &str, path: &str) -> String {
        format!("rust-analyzer cargo {package} {version} lib/macros/{path}!")
    }

    fn library(package: &str) -> String {
        format!("https://github.com/rust-lang/rust/library/{package}")
    }

    /// How many arguments are read of `text`, whose name starts at column 0 and each document
    /// of the index refers to one of `symbols`.
    fn read(text: &str, symbols: &[String]) -> Option<usize> {
        let end = i32::try_from(text.find('!').expect("an invocation")).expect("small");
        let mut index = scip::types::Index::new();
        for symbol in symbols {
            let mut document = scip::types::Document::new();
            document.relative_path = "a.rs".to_owned();
            document.position_encoding =
                scip::types::PositionEncoding::UTF8CodeUnitOffsetFromLineStart.into();
            document.occurrences.push(scip::types::Occurrence {
                symbol: symbol.clone(),
                range: vec![0, 0, end],
                ..Default::default()
            });
            index.documents.push(document);
        }
        let macros = StdMacros::of(&index, "a.rs", &Lines::new(text));
        let mac = syn::parse_str(text).expect("a macro invocation");
        macros.arguments(&mac).map(|arguments| arguments.len())
    }

    #[test]
    fn each_macro_of_the_list_is_read_as_the_index_names_it() {
        let std = library("std");
        for name in LISTS {
            let text = format!("{name}!(a, b = c, d == e,)");
            for path in [name.to_owned(), format!("builtin/{name}")] {
                assert_eq!(
                    read(&text, &[symbol("std", &std, &path)]),
                    Some(3),
                    "{path}"
                );
            }
        }
        let vec = |text| read(text, &[symbol("alloc", &library("alloc"), "vec")]);
        assert_eq!(vec("vec![]"), Some(0));
        assert_eq!(vec("vec![a, b,]"), Some(2));
        assert_eq!(vec("vec![a; b]"), Some(2));
        assert_eq!(vec("vec![a, b; c]"), None);
        assert_eq!(vec("vec![a; b, c]"), None);
        let matches = |text| read(text, &[symbol("core", &library("core"), "matches")]);
        assert_eq!(matches("matches!(a, | B | C if d,)"), Some(3));
        assert_eq!(matches("matches!(a)"), None);
        assert_eq!(read("dbg!(a)", &[symbol("std", &std, "dbg")]), None);
    }

    #[test]
    fn only_the_toolchains_own_macro_is_read_and_only_where_the_index_agrees() {
        let own = symbol("core", &library("core"), "assert_eq");
        let text = "assert_eq!(a, b)";
        assert_eq!(read(text, std::slice::from_ref(&own)), Some(2));
        assert_eq!(read(text, &[own.clone(), own.clone()]), Some(2));
        for other in [
            symbol("core", "0.1.0", "assert_eq"),
            symbol("core", &library("std"), "assert_eq"),
            symbol("kit", &library("kit"), "assert_eq"),
            "rust-analyzer cargo kit 0.1.0 lib/assert_eq!".to_owned(),
            "local 1".to_owned(),
        ] {
            assert_eq!(read(text, std::slice::from_ref(&other)), None, "{other}");
            assert_eq!(read(text, &[own.clone(), other.clone()]), None, "{other}");
        }
        assert_eq!(read(text, &[]), None);
    }
}
