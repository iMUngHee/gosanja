//! Braced arms of Rust's `cfg_select!` and the conventional `cfg_if!` syntax.
//! Leave unfamiliar token layouts to the analyser.
use ra_ap_cfg::{CfgExpr, CfgOptions};
use ra_ap_syntax::{AstNode, Edition, SourceFile, ast};

use super::possible;

fn predicate(header: &str, select: bool) -> Option<CfgExpr> {
    let header = header.trim_start_matches(',');
    let attr = if select {
        let condition = header.strip_suffix("=>")?;
        if condition == "_" {
            return Some(CfgExpr::All(Box::default()));
        }
        format!("#[cfg({condition})]")
    } else {
        if header == "else" {
            return Some(CfgExpr::All(Box::default()));
        }
        header
            .strip_prefix("else")
            .unwrap_or(header)
            .strip_prefix("if")?
            .to_owned()
    };
    let parsed = SourceFile::parse(&format!("{attr} fn item() {{}}"), Edition::CURRENT);
    if !parsed.errors().is_empty() {
        return None;
    }
    let meta = parsed
        .tree()
        .syntax()
        .descendants()
        .find_map(ast::CfgMeta::cast)?;
    Some(CfgExpr::parse_from_ast(meta.cfg_predicate()?))
}

pub(super) fn arms(
    call: &ast::MacroCall,
    cfg: &CfgOptions,
    include_selected: bool,
) -> Option<Vec<ast::TokenTree>> {
    let name = call.path()?.segment()?.name_ref()?;
    let select = match name.text() {
        "cfg_select" => true,
        "cfg_if" => false,
        _ => return None,
    };
    let tokens = call.token_tree()?;
    let mut header = String::new();
    let mut selected = false;
    let mut reachable = true;
    let mut ranges = vec![];
    for element in tokens.syntax().children_with_tokens().skip(1) {
        if element.kind().is_trivia() {
            continue;
        }
        if let Some(body) = element
            .as_node()
            .and_then(|n| ast::TokenTree::cast(n.clone()))
            && body.left_delimiter_token()?.text() == "{"
        {
            let expr = predicate(&header, select)?;
            let matches = cfg.check(&expr)?;
            if (include_selected || selected || !matches) && reachable && possible(&expr, cfg, true)
            {
                ranges.push(body);
            }
            selected |= matches;
            reachable &= possible(&expr, cfg, false);
            header.clear();
        } else {
            header.push_str(&element.to_string());
        }
    }
    Some(ranges)
}

// Parse only the written arm as items, in its original module's directory.
pub(super) fn items(body: &ast::TokenTree) -> Option<SourceFile> {
    let text = body.syntax().text().to_string();
    let items = text.strip_prefix('{')?.strip_suffix('}')?;
    Some(SourceFile::parse(items, Edition::CURRENT).tree())
}
