//! 用 CSS 词法边界把模板的静态类名定位到样式规则。
use cssparser::{Parser, ParserInput, Token};
use std::ops::Range;

/// 收集选择器中每个同名类；忽略注释、字符串和声明值。
pub(super) fn selectors(text: &str, name: &str) -> Vec<Range<usize>> {
    let mut input = ParserInput::new(text);
    let mut result = Vec::new();
    rules(&mut Parser::new(&mut input), name, &mut result, 0);
    result
}

/// 只有遇到规则块才确认前面的词属于选择器，支持媒体查询和嵌套规则。
fn rules(parser: &mut Parser<'_, '_>, name: &str, result: &mut Vec<Range<usize>>, depth: usize) {
    if depth > 32 {
        return;
    }
    let mut candidates = Vec::new();
    let mut dot = false;
    loop {
        let start = parser.position().byte_index();
        let Ok(token) = parser.next_including_whitespace_and_comments() else {
            break;
        };
        match token {
            Token::Delim('.') => {
                dot = true;
                continue;
            }
            Token::Ident(value) if dot && value.as_ref() == name => {
                candidates.push(start..parser.position().byte_index())
            }
            Token::Semicolon => candidates.clear(),
            Token::CurlyBracketBlock => {
                result.append(&mut candidates);
                let _: Result<_, cssparser::ParseError<'_, ()>> =
                    parser.parse_nested_block(|inner| {
                        rules(inner, name, result, depth + 1);
                        Ok(())
                    });
            }
            _ => {}
        }
        dot = false;
    }
}

/// 只把类绑定的值、数组项、条件分支和对象键作为类名；对象值仍由 JS 作用域解析。
pub(super) fn bound_class(value: &str, at: usize) -> Option<&str> {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::Expression;
    use oxc_parser::Parser as JsParser;
    use oxc_span::{GetSpan, SourceType};
    let arena = Allocator::default();
    let ast = JsParser::new(&arena, value, SourceType::ts())
        .parse_expression()
        .ok()?;
    let mut pending = vec![&ast];
    while let Some(expr) = pending.pop() {
        let span = expr.span();
        if !(span.start as usize..span.end as usize).contains(&at) {
            continue;
        }
        let text = match expr.get_inner_expression() {
            Expression::StringLiteral(s) => s
                .span
                .source_text(value)
                .get(1..s.span.size() as usize - 1)?,
            Expression::ArrayExpression(a) => {
                pending.extend(a.elements.iter().filter_map(|v| v.as_expression()));
                continue;
            }
            Expression::ConditionalExpression(c) => {
                pending.extend([&c.consequent, &c.alternate]);
                continue;
            }
            Expression::LogicalExpression(l) => {
                pending.push(&l.right);
                continue;
            }
            Expression::ObjectExpression(o) => {
                let key = o.properties.iter().find_map(|p| {
                    let oxc_ast::ast::ObjectPropertyKind::ObjectProperty(p) = p else {
                        return None;
                    };
                    let s = p.key.span();
                    (!p.computed && (s.start as usize..s.end as usize).contains(&at))
                        .then_some(s.source_text(value))
                })?;
                key.trim_matches(['\'', '"'])
            }
            _ => return None,
        };
        return text.split_whitespace().find(|part| {
            let start = part.as_ptr() as usize - value.as_ptr() as usize;
            (start..start + part.len()).contains(&at)
        });
    }
    None
}
