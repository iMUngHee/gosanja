//! What an included file refers to outside its definitions.
//!
//! A `use` at the top of a file belongs to the file's module. An included file is no module's
//! own, so nothing in its document would say who refers there. The compiler puts the file's
//! text where `include!` stands, and so are these references: at the argument of the call.
//!
//! A file that several calls take in is indexed for each, and has one document in the end.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use ra_ap_hir::MacroCallId;
use ra_ap_ide::{FileId, RootDatabase, TextRange};
use ra_ap_ide_db::line_index;
use scip::types::{Document, Occurrence};

use super::source::scip_range;
use crate::index::files::Call;

/// An included file's document.
pub(super) struct Included {
    /// The call that takes the file in.
    call: Call,
    /// What the document's definitions cover, in order and apart from one another.
    bodies: Vec<TextRange>,
    /// The occurrences that refer to something outside `bodies`, by their place in the document.
    outside: Vec<usize>,
}

/// A name in a document that is not a local variable's.
pub(super) struct Name {
    pub(super) occurrence: usize,
    pub(super) range: TextRange,
    /// Whether it is written where the definition it names is.
    pub(super) definition: bool,
    /// What that definition covers in the document.
    pub(super) body: Option<TextRange>,
}

impl Included {
    pub(super) fn new(call: Call, names: &[Name]) -> Self {
        let mut covered: Vec<TextRange> = names
            .iter()
            .filter(|name| name.definition)
            .filter_map(|name| name.body)
            .collect();
        covered.sort_by_key(|body| body.start());
        let mut bodies: Vec<TextRange> = Vec::new();
        for body in covered {
            match bodies.last_mut() {
                Some(last) if last.contains(body.start()) => *last = last.cover(body),
                _ => bodies.push(body),
            }
        }
        let mut included = Self {
            call,
            bodies,
            outside: Vec::new(),
        };
        included.outside = names
            .iter()
            .filter(|name| !name.definition && !included.covers(name.range))
            .map(|name| name.occurrence)
            .collect();
        included
    }

    fn covers(&self, range: TextRange) -> bool {
        let next = self
            .bodies
            .partition_point(|body| body.start() <= range.start());
        next.checked_sub(1)
            .is_some_and(|at| self.bodies[at].contains_range(range))
    }
}

/// A document with its file, the label of the unit it belongs to and what it is included as.
pub(super) struct Placed {
    pub(super) document: Document,
    pub(super) file: FileId,
    pub(super) label: Option<String>,
    pub(super) included: Option<Included>,
}

/// Moves the references that no definition of an included file covers to the call.
pub(super) fn place(db: &RootDatabase, documents: &mut [Placed]) {
    let of = |placed: &Placed| {
        let include = placed.included.as_ref().map(|included| included.call.id);
        (placed.label.clone(), placed.file, include)
    };
    let by_file = documents
        .iter()
        .enumerate()
        .map(|(at, placed)| (of(placed), at))
        .collect();
    for at in 0..documents.len() {
        let Some((to, range)) = destination(documents, &by_file, at) else {
            continue;
        };
        let range = scip_range(line_index(db, documents[to].file), range);
        for symbol in taken(&mut documents[at]) {
            documents[to].document.occurrences.push(Occurrence {
                range: range.clone(),
                symbol,
                ..Occurrence::default()
            });
        }
    }
}

/// The call that takes in the file of the document `at`, in the first document in which a
/// definition covers it. A module's own file has one that covers all of it.
fn destination(
    documents: &[Placed],
    by_file: &HashMap<(Option<String>, FileId, Option<MacroCallId>), usize>,
    at: usize,
) -> Option<(usize, TextRange)> {
    let mut inner = documents[at].included.as_ref()?;
    loop {
        let Call {
            at: name, within, ..
        } = inner.call;
        let to = *by_file.get(&(documents[at].label.clone(), name.file_id, within))?;
        match &documents[to].included {
            Some(outer) if !outer.covers(name.range) => inner = outer,
            _ => return Some((to, name.range)),
        }
    }
}

/// Takes out the symbols that the document refers to outside its definitions, each once.
fn taken(placed: &mut Placed) -> BTreeSet<String> {
    let mut symbols = BTreeSet::new();
    let Some(included) = &mut placed.included else {
        return symbols;
    };
    let mut outside = std::mem::take(&mut included.outside).into_iter().peekable();
    let occurrences = std::mem::take(&mut placed.document.occurrences);
    for (at, occurrence) in occurrences.into_iter().enumerate() {
        if outside.next_if_eq(&at).is_some() {
            symbols.insert(occurrence.symbol);
        } else {
            placed.document.occurrences.push(occurrence);
        }
    }
    symbols
}

/// One document for each file: the first, with what the file defines and refers to only where
/// another call takes it in. Its local symbols are the same in every place.
pub(super) fn unite(documents: Vec<Placed>) -> Vec<Document> {
    let mut united: Vec<Document> = Vec::with_capacity(documents.len());
    let mut first = HashMap::new();
    for Placed {
        document,
        file,
        label,
        ..
    } in documents
    {
        match first.entry((label, file)) {
            Entry::Vacant(entry) => {
                entry.insert(united.len());
                united.push(document);
            }
            Entry::Occupied(entry) => add(&mut united[*entry.get()], document),
        }
    }
    united
}

fn add(to: &mut Document, document: Document) {
    let known: HashSet<(&[i32], &str)> = to
        .occurrences
        .iter()
        .map(|known| (known.range.as_slice(), known.symbol.as_str()))
        .collect();
    let new: Vec<Occurrence> = document
        .occurrences
        .into_iter()
        .filter(|occurrence| {
            !occurrence.symbol.starts_with("local ")
                && !known.contains(&(occurrence.range.as_slice(), occurrence.symbol.as_str()))
        })
        .collect();
    to.occurrences.extend(new);
    to.symbols.extend(document.symbols);
}
