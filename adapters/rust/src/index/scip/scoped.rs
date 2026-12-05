use ra_ap_ide::FileRange;
use rustc_hash::FxHashMap;
use scip::types::SymbolRole;

use super::part::IndexedDocument;
use super::scope::SplitScope;
use super::symbols::ScopeProposal;

type ItemIdentity = (String, FileRange);

pub(super) fn scoped_symbols(
    documents: &[IndexedDocument],
    published: &[bool],
    split: &SplitScope,
) -> FxHashMap<ItemIdentity, String> {
    let mut definitions = FxHashMap::<String, Vec<FileRange>>::default();
    let mut observed = FxHashMap::<ItemIdentity, Option<ScopeProposal>>::default();
    for (doc, _) in documents.iter().zip(published).filter(|(_, keep)| **keep) {
        for item in &doc.items {
            let occurrence = &doc.document.occurrences[item.occurrence];
            let before = split.canonical(&occurrence.symbol).into_owned();
            if occurrence.symbol_roles == SymbolRole::Definition as i32 {
                let sites = definitions.entry(before.clone()).or_default();
                if !sites.contains(&item.definition) {
                    sites.push(item.definition);
                }
            }
            let proposal = item.proposal.as_ref().map(|proposal| ScopeProposal {
                owner: proposal.owner,
                owner_symbol: split.canonical(&proposal.owner_symbol).into_owned(),
                symbol: split.canonical(&proposal.symbol).into_owned(),
            });
            // A later observation cannot restore a proposal lost to disagreement.
            observed
                .entry((before, item.definition))
                .and_modify(|first| {
                    if *first != proposal {
                        *first = None;
                    }
                })
                .or_insert(proposal);
        }
    }
    let mut contenders = FxHashMap::<String, Option<ItemIdentity>>::default();
    for ((before, site), proposal) in observed {
        let Some(proposal) = proposal else { continue };
        if definitions.get(&proposal.owner_symbol).map(Vec::as_slice) != Some(&[proposal.owner])
            || !definitions
                .get(&before)
                .is_some_and(|sites| sites.contains(&site))
            || definitions.contains_key(&proposal.symbol)
        {
            continue;
        }
        contenders
            .entry(proposal.symbol)
            .and_modify(|first| *first = None)
            .or_insert(Some((before, site)));
    }
    contenders
        .into_iter()
        .filter_map(|(after, before)| Some((before?, after)))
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
