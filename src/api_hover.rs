//! 为全局 uni 对象的公开方法返回离线说明，链接由宿主的 Markdown 悬停卡片打开。
use crate::{
    UniApp,
    events::{component, cursor_byte, position},
};
use openidea_plugin::{
    Position, Range, host,
    hover::{Document, Hover, HoverProvider},
};
use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::Expression};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

static DOCS: &[(&str, &str)] = include!("api_docs.inc.rs");

impl HoverProvider for UniApp {
    /// 先按光标下的 API 名快速过滤，再验证语法和绑定，避免把字符串或同名局部对象当作 uni。
    fn hover(&mut self, doc: &Document, at: Position) -> Option<Hover> {
        let cursor = cursor_byte(&doc.text, at)?;
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
        let before = doc.text[..cursor].trim_end_matches(word);
        let start = before.len();
        let end = doc.text.len() - doc.text[cursor..].trim_start_matches(word).len();
        if cursor >= end || !before.trim_end().ends_with('.') {
            return None;
        }
        let name = &doc.text[start..end];
        let index = DOCS.binary_search_by_key(&name, |(key, _)| *key).ok()?;
        let project = host::project_of(&doc.path)?;
        if !["", "src/"].iter().any(|dir| {
            project.exists(&format!("{dir}pages.json")).unwrap_or(false)
                && project
                    .exists(&format!("{dir}manifest.json"))
                    .unwrap_or(false)
        }) {
            return None;
        }
        let (script, base, ty) = if doc.language == "vue" {
            let blocks = component(&doc.text, usize::MAX)?.scripts;
            let b = blocks.into_iter().find(|b| b.range.contains(&cursor))?;
            (&doc.text[b.range.clone()], b.range.start, b.ty)
        } else {
            (doc.text.as_str(), 0, SourceType::from_path(&doc.path).ok()?)
        };
        let arena = Allocator::default();
        let program = Parser::new(&arena, script, ty).parse().program;
        let semantic = SemanticBuilder::new().build(&program).semantic;
        for node in semantic.nodes().iter() {
            let AstKind::StaticMemberExpression(m) = node.kind() else {
                continue;
            };
            if base + m.property.span.start as usize != start
                || base + m.property.span.end as usize != end
            {
                continue;
            }
            let Expression::Identifier(id) = m.object.get_inner_expression() else {
                return None;
            };
            if id.name != "uni"
                || semantic
                    .scoping()
                    .get_reference(id.reference_id.get()?)
                    .symbol_id()
                    .is_some()
            {
                return None;
            }
            return Some(Hover::new(DOCS[index].1).range(Range::new(
                position(&doc.text, start),
                position(&doc.text, end),
            )));
        }
        None
    }
}
