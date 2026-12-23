use ra_ap_ide::{
    FileRange, Moniker, MonikerDescriptorKind, MonikerResult, SymbolInformationKind, TokenId,
    TokenStaticData,
};
use rustc_hash::FxHashMap;
use scip::types::{
    PositionEncoding, Signature, Symbol, SymbolInformation, descriptor::Suffix,
    symbol_information::Kind,
};

use super::names::Names;

/// A name under the function whose body declares the item a definition is or belongs to.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ScopeProposal {
    pub(super) owner: FileRange,
    pub(super) owner_symbol: String,
    /// The item: a field's type, a method's impl. All that belongs to it is renamed or none.
    pub(super) item: FileRange,
    /// Whether the symbol is an impl's, which has no definition and which impls share.
    pub(super) is_impl: bool,
    pub(super) symbol: String,
}

pub(super) fn information(
    symbol: String,
    enclosing_symbol: Option<String>,
    token: &TokenStaticData,
) -> SymbolInformation {
    let signature_documentation = token.signature.clone().map(|text| {
        let mut signature = Signature {
            language: "rust".to_owned(),
            text,
            ..Signature::default()
        };
        // rust-analyzer writes a signature as a document and gives it the position encoding,
        // a field a signature does not declare. It is written all the same, so that the
        // bytes are those of the stock analyser's index.
        signature.special_fields.mut_unknown_fields().add_varint(
            POSITION_ENCODING_FIELD,
            PositionEncoding::UTF8CodeUnitOffsetFromLineStart as u64,
        );
        signature
    });
    SymbolInformation {
        symbol,
        documentation: token
            .documentation
            .iter()
            .map(|doc| doc.as_str().to_owned())
            .collect(),
        kind: kind(token.kind).into(),
        display_name: token.display_name.clone().unwrap_or_default(),
        signature_documentation: signature_documentation.into(),
        enclosing_symbol: enclosing_symbol.unwrap_or_default(),
        ..SymbolInformation::default()
    }
}

/// `Document.position_encoding`'s field number in the SCIP schema.
const POSITION_ENCODING_FIELD: u32 = 6;

fn kind(kind: SymbolInformationKind) -> Kind {
    match kind {
        SymbolInformationKind::AssociatedType => Kind::AssociatedType,
        SymbolInformationKind::Attribute => Kind::Attribute,
        SymbolInformationKind::Constant => Kind::Constant,
        SymbolInformationKind::Enum => Kind::Enum,
        SymbolInformationKind::EnumMember => Kind::EnumMember,
        SymbolInformationKind::Field => Kind::Field,
        SymbolInformationKind::Function => Kind::Function,
        SymbolInformationKind::Macro => Kind::Macro,
        SymbolInformationKind::Method => Kind::Method,
        SymbolInformationKind::Module => Kind::Module,
        SymbolInformationKind::Parameter => Kind::Parameter,
        SymbolInformationKind::SelfParameter => Kind::SelfParameter,
        SymbolInformationKind::StaticMethod => Kind::StaticMethod,
        SymbolInformationKind::StaticVariable => Kind::StaticVariable,
        SymbolInformationKind::Struct => Kind::Struct,
        SymbolInformationKind::Trait => Kind::Trait,
        SymbolInformationKind::TraitMethod => Kind::TraitMethod,
        SymbolInformationKind::Type => Kind::Type,
        SymbolInformationKind::TypeAlias => Kind::TypeAlias,
        SymbolInformationKind::TypeParameter => Kind::TypeParameter,
        SymbolInformationKind::Union => Kind::Union,
        SymbolInformationKind::Variable => Kind::Variable,
    }
}

#[derive(Clone)]
pub(super) struct TokenSymbols {
    pub(super) symbol: String,
    /// The definition around this one, when the symbol is local.
    pub(super) enclosing_symbol: Option<String>,
    /// Inherent impls of one type are not told apart by their symbols.
    pub(super) inherent_impl: bool,
    pub(super) proposal: Option<ScopeProposal>,
    pub(super) enclosing_definition: Option<FileRange>,
}

/// The symbol of each token of one part; local symbols are numbered within a document.
pub(super) struct SymbolGenerator<'a> {
    names: &'a Names<'a>,
    known: FxHashMap<TokenId, Option<TokenSymbols>>,
    pub(super) local_count: usize,
}

impl<'a> SymbolGenerator<'a> {
    pub(super) fn new(names: &'a Names<'a>) -> Self {
        Self {
            names,
            known: FxHashMap::default(),
            local_count: 0,
        }
    }

    pub(super) fn of(&mut self, id: TokenId, token: &TokenStaticData) -> Option<TokenSymbols> {
        let names = self.names;
        let local_count = &mut self.local_count;
        let file = token.definition.map(|site| site.file_id);
        self.known
            .entry(id)
            .or_insert_with(|| {
                Some(match token.moniker.as_ref()? {
                    MonikerResult::Moniker(moniker) => TokenSymbols {
                        symbol: scip::symbol::format_symbol(names.symbol(moniker, file)),
                        enclosing_symbol: None,
                        proposal: scope_proposal(names, moniker, token),
                        enclosing_definition: None,
                        // An inherent impl is `impl#[SelfType]`.
                        inherent_impl: matches!(
                            &*moniker.identifier.description,
                            [.., descriptor, _]
                                if descriptor.desc == MonikerDescriptorKind::Type
                                    && descriptor.name == "impl"
                        ),
                    },
                    MonikerResult::Local { enclosing_moniker } => {
                        let local = Symbol::new_local(*local_count);
                        *local_count += 1;
                        TokenSymbols {
                            symbol: scip::symbol::format_symbol(local),
                            enclosing_symbol: enclosing_moniker
                                .as_ref()
                                .map(|moniker| names.symbol(moniker, file))
                                .map(scip::symbol::format_symbol),
                            inherent_impl: false,
                            proposal: None,
                            enclosing_definition: token
                                .lexical_parent
                                .as_ref()
                                .map(|(site, _)| *site),
                        }
                    }
                })
            })
            .clone()
    }
}

fn scope_proposal(
    names: &Names<'_>,
    item: &Moniker,
    token: &TokenStaticData,
) -> Option<ScopeProposal> {
    let (owner_site, owner) = token.lexical_parent.as_ref()?;
    let item_symbol = names.symbol(item, token.definition.map(|site| site.file_id));
    let mut parent = names.symbol(owner, Some(owner_site.file_id));
    if parent.package != item_symbol.package {
        return None;
    }
    let owner_symbol = scip::symbol::format_symbol(parent.clone());
    // What follows the module: the item itself, or its type or impl and then the item.
    parent.descriptors.extend(
        item_symbol
            .descriptors
            .into_iter()
            .skip_while(|descriptor| descriptor.suffix == Suffix::Namespace.into()),
    );
    Some(ScopeProposal {
        owner: *owner_site,
        owner_symbol,
        item: token.body_item?,
        is_impl: item
            .identifier
            .description
            .last()
            .is_some_and(|last| last.desc == MonikerDescriptorKind::TypeParameter),
        symbol: scip::symbol::format_symbol(parent),
    })
}
