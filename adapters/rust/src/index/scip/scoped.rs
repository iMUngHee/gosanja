use ra_ap_ide::FileRange;
use rustc_hash::{FxHashMap, FxHashSet};
use scip::types::SymbolRole;

use super::part::IndexedDocument;
use super::scope::SplitScope;
use super::symbols::ScopeProposal;

type ItemIdentity = (String, FileRange);
/// An item declared in a body and the symbol of the function around it. Two packages can compile
/// one file, and what one of them observes says nothing about the other.
type BodyItem = (FileRange, String);

impl ScopeProposal {
    fn body_item(&self) -> BodyItem {
        (self.item, self.owner_symbol.clone())
    }
}

/// The names of one definition proposed by the documents that name it.
#[derive(Default)]
struct Observed {
    /// The proposal, unless a document made another one or none.
    agreed: Option<ScopeProposal>,
    /// The body items any document found the definition to belong to.
    items: Vec<BodyItem>,
}

pub(super) fn scoped_symbols(
    documents: &[IndexedDocument],
    published: &[bool],
    split: &SplitScope,
) -> FxHashMap<ItemIdentity, String> {
    let named = || {
        documents
            .iter()
            .zip(published)
            .filter(|(_, keep)| **keep)
            .flat_map(|(doc, _)| {
                doc.items
                    .iter()
                    .map(|item| (item, &doc.document.occurrences[item.occurrence]))
            })
    };
    // Few definitions are declared in a body. Only what names one of them matters below, and
    // the definitions, which can own an item or have the name proposed for it.
    let proposed: FxHashSet<FileRange> = named()
        .filter(|(item, _)| item.proposal.is_some())
        .map(|(item, _)| item.definition)
        .collect();
    let mut definitions = FxHashMap::<String, Vec<FileRange>>::default();
    let mut observed = FxHashMap::<ItemIdentity, Observed>::default();
    for (item, occurrence) in named() {
        let defines = occurrence.symbol_roles == SymbolRole::Definition as i32;
        let candidate = proposed.contains(&item.definition);
        if !defines && !candidate {
            continue;
        }
        let before = split.canonical(&occurrence.symbol).into_owned();
        if defines {
            let sites = definitions.entry(before.clone()).or_default();
            if !sites.contains(&item.definition) {
                sites.push(item.definition);
            }
        }
        if !candidate {
            continue;
        }
        let proposal = item.proposal.as_ref().map(|proposal| ScopeProposal {
            owner_symbol: split.canonical(&proposal.owner_symbol).into_owned(),
            symbol: split.canonical(&proposal.symbol).into_owned(),
            ..proposal.clone()
        });
        let body_item = proposal.as_ref().map(ScopeProposal::body_item);
        // A later observation cannot restore a proposal lost to disagreement.
        let known = observed
            .entry((before, item.definition))
            .and_modify(|known| {
                if known.agreed != proposal {
                    known.agreed = None;
                }
            })
            .or_insert_with(|| Observed {
                agreed: proposal,
                items: Vec::new(),
            });
        if let Some(item) = body_item
            && !known.items.contains(&item)
        {
            known.items.push(item);
        }
    }
    // Two definitions cannot take one name. Impls of one type share theirs.
    let mut takers = FxHashMap::<&str, usize>::default();
    for known in observed.values() {
        if let Some(proposal) = known.agreed.as_ref().filter(|proposal| !proposal.is_impl) {
            *takers.entry(&proposal.symbol).or_default() += 1;
        }
    }
    let accepted = |(before, site): &ItemIdentity, proposal: &ScopeProposal| {
        definitions.get(&proposal.owner_symbol).map(Vec::as_slice) == Some(&[proposal.owner])
            && (proposal.is_impl
                || (takers.get(proposal.symbol.as_str()) == Some(&1)
                    && !definitions.contains_key(&proposal.symbol)
                    // No occurrence defines a member that a macro in the item writes.
                    && definitions.get(before).map_or(proposal.item != *site, |sites| {
                        sites.contains(site)
                    })))
    };
    let refused: FxHashSet<BodyItem> = observed
        .iter()
        .filter(|(identity, known)| {
            !known
                .agreed
                .as_ref()
                .is_some_and(|proposal| accepted(identity, proposal))
        })
        .flat_map(|(_, known)| known.items.iter().cloned())
        .collect();
    observed
        .into_iter()
        .filter_map(|(identity, known)| Some((identity, known.agreed?)))
        .filter(|(_, proposal)| !refused.contains(&proposal.body_item()))
        .map(|(identity, proposal)| (identity, proposal.symbol))
        .collect()
}

pub(super) fn rewrite(
    scoped: &FxHashMap<ItemIdentity, String>,
    split: &SplitScope,
    raw: &mut String,
    site: Option<FileRange>,
) {
    let Some(site) = site else { return };
    let before = split.canonical(raw);
    let Some(after) = scoped.get(&(before.into_owned(), site)) else {
        return;
    };
    // Keep the document's unit name until the parent process restores the published name.
    let old_descriptors = raw
        .splitn(5, ' ')
        .nth(4)
        .expect("a global SCIP symbol has descriptors");
    let new_descriptors = after
        .splitn(5, ' ')
        .nth(4)
        .expect("a qualified SCIP symbol has descriptors");
    raw.truncate(raw.len() - old_descriptors.len());
    raw.push_str(new_descriptors);
}
