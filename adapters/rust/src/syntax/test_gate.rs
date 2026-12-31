use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Meta, Token};

use gosanja_schema::position::Range;

use super::position;

type Args = Punctuated<Meta, Token![,]>;

fn args(list: &syn::MetaList) -> Option<Args> {
    list.parse_args_with(Args::parse_terminated).ok()
}

fn name(meta: &Meta) -> Option<&syn::Ident> {
    meta.path().get_ident()
}

/// Whether a condition holds, or nothing where that takes more than knowing about tests.
type Truth = Option<bool>;

/// What a condition is in every build without tests, and in every one with them.
#[derive(Clone, Copy)]
struct Gate {
    prod: Truth,
    test: Truth,
}

impl Gate {
    const OPEN: Self = Self::always(Some(true));
    const UNKNOWN: Self = Self::always(None);

    const fn always(truth: Truth) -> Self {
        Self {
            prod: truth,
            test: truth,
        }
    }

    fn join(self, other: Self, join: fn(Truth, Truth) -> Truth) -> Self {
        Self {
            prod: join(self.prod, other.prod),
            test: join(self.test, other.test),
        }
    }

    /// No build without tests has the item. One with them can still lack it, for a reason that is
    /// not known here, and then the index has no definition to mark.
    fn is_test_only(self) -> bool {
        self.prod == Some(false) && self.test != Some(false)
    }
}

fn both(left: Truth, right: Truth) -> Truth {
    match (left, right) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn either(left: Truth, right: Truth) -> Truth {
    both(left.map(|truth| !truth), right.map(|truth| !truth)).map(|truth| !truth)
}

fn value(meta: &Meta) -> Gate {
    let Meta::List(list) = meta else {
        return if meta.path().is_ident("test") && matches!(meta, Meta::Path(_)) {
            Gate {
                prod: Some(false),
                test: Some(true),
            }
        } else {
            Gate::UNKNOWN
        };
    };
    let Some(operands) = args(list) else {
        return Gate::UNKNOWN;
    };
    let mut values = operands.iter().map(value);
    if list.path.is_ident("not") {
        let (Some(value), None) = (values.next(), values.next()) else {
            return Gate::UNKNOWN;
        };
        Gate {
            prod: value.prod.map(|truth| !truth),
            test: value.test.map(|truth| !truth),
        }
    } else if list.path.is_ident("all") {
        values.fold(Gate::OPEN, |all, value| all.join(value, both))
    } else if list.path.is_ident("any") {
        values.fold(Gate::always(Some(false)), |any, value| {
            any.join(value, either)
        })
    } else {
        Gate::UNKNOWN
    }
}

fn cfg_attr(meta: &Meta, check: fn(&Meta) -> bool) -> bool {
    match meta {
        Meta::List(list) if list.path.is_ident("cfg_attr") => {
            args(list).is_none_or(|args| args.iter().skip(1).any(check))
        }
        _ => false,
    }
}

fn yields_cfg(meta: &Meta) -> bool {
    meta.path().is_ident("cfg") || cfg_attr(meta, yields_cfg)
}

fn rewrites(meta: &Meta) -> bool {
    let Some(ident) = name(meta) else { return true };
    if ident == "cfg_attr" {
        return cfg_attr(meta, rewrites);
    }
    !matches!(
        ident.to_string().as_str(),
        "cfg"
            | "doc"
            | "allow"
            | "warn"
            | "deny"
            | "forbid"
            | "expect"
            | "inline"
            | "cold"
            | "track_caller"
            | "must_use"
            | "repr"
            | "non_exhaustive"
            | "deprecated"
            | "path"
            | "macro_use"
            | "macro_export"
            | "ignore"
            | "should_panic"
            | "automatically_derived"
            | "link_section"
            | "export_name"
            | "used"
            | "target_feature"
            | "feature"
            | "no_std"
            | "no_main"
            | "no_implicit_prelude"
            | "recursion_limit"
            | "type_length_limit"
            | "windows_subsystem"
            | "crate_type"
            | "crate_name"
    )
}

#[derive(Clone, Copy)]
struct Context {
    gate: Gate,
    rewritable: bool,
}

impl Context {
    fn enter(self, attrs: &[Attribute], is_item: bool) -> Self {
        let mut gate = self.gate;
        if is_item {
            for attr in attrs {
                let meta = &attr.meta;
                if let Meta::List(list) = meta
                    && list.path.is_ident("cfg")
                {
                    let own = list.parse_args::<Meta>().ok().filter(|_| !self.rewritable);
                    let own = own.map_or(Gate::UNKNOWN, |meta| value(&meta));
                    gate = gate.join(own, both);
                } else if cfg_attr(meta, yields_cfg) {
                    gate = gate.join(Gate::UNKNOWN, both);
                }
            }
        }
        Self {
            gate,
            rewritable: self.rewritable || attrs.iter().any(|attr| rewrites(&attr.meta)),
        }
    }
}

struct Items {
    context: Context,
    ranges: Vec<Range>,
}

impl Items {
    fn node(
        &mut self,
        attrs: &[Attribute],
        item: bool,
        node: &impl Spanned,
        nested: impl FnOnce(&mut Self),
    ) {
        let parent = self.context;
        self.context = parent.enter(attrs, item);
        if self.context.gate.is_test_only() {
            self.ranges.push(position::range(node.span()));
        } else {
            nested(self);
        }
        self.context = parent;
    }
}

macro_rules! nested {
    ($item:expr; $($visit:ident : $type:ident),* $(,)?) => {$(
        fn $visit(&mut self, node: &'ast syn::$type) {
            self.node(&node.attrs, $item, node, |this| visit::$visit(this, node));
        }
    )*};
}

impl<'ast> Visit<'ast> for Items {
    nested! {
        true;
        visit_item_fn: ItemFn,
        visit_impl_item_fn: ImplItemFn,
        visit_trait_item_fn: TraitItemFn,
        visit_item_struct: ItemStruct,
        visit_item_enum: ItemEnum,
        visit_item_union: ItemUnion,
        visit_item_type: ItemType,
        visit_item_const: ItemConst,
        visit_item_static: ItemStatic,
        visit_item_trait: ItemTrait,
        visit_item_trait_alias: ItemTraitAlias,
        visit_item_mod: ItemMod,
        visit_impl_item_const: ImplItemConst,
        visit_impl_item_type: ImplItemType,
        visit_trait_item_const: TraitItemConst,
        visit_trait_item_type: TraitItemType,
        visit_foreign_item_fn: ForeignItemFn,
        visit_foreign_item_static: ForeignItemStatic,
        visit_foreign_item_type: ForeignItemType,
        visit_variant: Variant,
        visit_file: File,
        visit_item_impl: ItemImpl,
        visit_item_foreign_mod: ItemForeignMod,
        visit_item_use: ItemUse,
        visit_item_extern_crate: ItemExternCrate,
        visit_field: Field,
        visit_item_macro: ItemMacro,
        visit_impl_item_macro: ImplItemMacro,
        visit_trait_item_macro: TraitItemMacro,
        visit_foreign_item_macro: ForeignItemMacro,
    }

    nested! {
        false;
        visit_local: Local,
        visit_stmt_macro: StmtMacro,
        visit_arm: Arm,
        visit_field_value: FieldValue,
        visit_field_pat: FieldPat,
        visit_pat_type: PatType,
        visit_pat_ident: PatIdent,
        visit_pat_or: PatOr,
        visit_pat_paren: PatParen,
        visit_pat_reference: PatReference,
        visit_pat_rest: PatRest,
        visit_pat_slice: PatSlice,
        visit_pat_struct: PatStruct,
        visit_pat_tuple: PatTuple,
        visit_pat_tuple_struct: PatTupleStruct,
        visit_pat_wild: PatWild,
        visit_receiver: Receiver,
        visit_lifetime_param: LifetimeParam,
        visit_type_param: TypeParam,
        visit_const_param: ConstParam,
        visit_expr_array: ExprArray,
        visit_expr_assign: ExprAssign,
        visit_expr_async: ExprAsync,
        visit_expr_await: ExprAwait,
        visit_expr_binary: ExprBinary,
        visit_expr_block: ExprBlock,
        visit_expr_break: ExprBreak,
        visit_expr_call: ExprCall,
        visit_expr_cast: ExprCast,
        visit_expr_closure: ExprClosure,
        visit_expr_const: ExprConst,
        visit_expr_continue: ExprContinue,
        visit_expr_field: ExprField,
        visit_expr_for_loop: ExprForLoop,
        visit_expr_group: ExprGroup,
        visit_expr_if: ExprIf,
        visit_expr_index: ExprIndex,
        visit_expr_infer: ExprInfer,
        visit_expr_let: ExprLet,
        visit_expr_lit: ExprLit,
        visit_expr_loop: ExprLoop,
        visit_expr_macro: ExprMacro,
        visit_expr_match: ExprMatch,
        visit_expr_method_call: ExprMethodCall,
        visit_expr_paren: ExprParen,
        visit_expr_path: ExprPath,
        visit_expr_range: ExprRange,
        visit_expr_raw_addr: ExprRawAddr,
        visit_expr_reference: ExprReference,
        visit_expr_repeat: ExprRepeat,
        visit_expr_return: ExprReturn,
        visit_expr_struct: ExprStruct,
        visit_expr_try: ExprTry,
        visit_expr_try_block: ExprTryBlock,
        visit_expr_tuple: ExprTuple,
        visit_expr_unary: ExprUnary,
        visit_expr_unsafe: ExprUnsafe,
        visit_expr_while: ExprWhile,
        visit_expr_yield: ExprYield,
    }
}

/// The parts of a file that no build without tests has, in order and apart from each other. What a
/// macro in one writes from its arguments stands there as well.
pub(super) fn ranges(file: &syn::File) -> Vec<Range> {
    let mut items = Items {
        context: Context {
            gate: Gate::OPEN,
            rewritable: false,
        },
        ranges: Vec::new(),
    };
    items.visit_file(file);
    items.ranges.sort_unstable();
    items.ranges
}
