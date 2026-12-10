//! 识别当前 Vue 文档光标处的引用，交给模板、脚本和样式解析器。
use crate::UniApp;
use html5gum::{DefaultEmitter, Token, Tokenizer, emitters::default::StartTag};
use openidea_plugin::{
    Location, Position, Range, host,
    providers::{Document, Providers},
};
use oxc_ast::ast::{
    Expression, ObjectExpression, ObjectProperty, ObjectPropertyKind, Program, Statement,
};
use oxc_span::SourceType;
use std::ops::Range as ByteRange;

/// OpenIDEA 的列以 UTF-16 计数，解析器的范围以原始 UTF-8 字节计数。
pub(super) fn cursor_byte(text: &str, at: Position) -> Option<usize> {
    let mut start = 0;
    let mut lines = text.split_inclusive('\n');
    for _ in 0..at.line {
        start += lines.next()?.len();
    }
    let mut col = 0;
    for (i, ch) in lines.next()?.char_indices() {
        if col == at.character {
            return Some(start + i);
        }
        col += ch.len_utf16() as u32;
    }
    None
}

/// 由原始文档计算位置，避免 CRLF、中文或 emoji 造成目标偏移。
pub(super) fn position(text: &str, offset: usize) -> Position {
    let before = &text[..offset];
    let line = before.bytes().filter(|&b| b == b'\n').count();
    let last = before.rsplit('\n').next().unwrap_or_default();
    Position::new(line as u32, last.encode_utf16().count() as u32)
}

/// 从原文提取属性值，按原始字节计算位置。
fn attribute(raw: &str) -> Option<&str> {
    let value = raw.split_once('=')?.1.trim_start();
    match value.chars().next()? {
        quote @ ('\'' | '"') => value.strip_prefix(quote)?.strip_suffix(quote),
        _ => Some(value),
    }
}

pub(super) enum TemplateTarget<'a> {
    Expression(Vec<String>),
    Script,
    Class(&'a str),
    Tag(&'a str),
    Slot(&'a str, &'a str),
    Child(&'a str, String, bool),
    Local(ByteRange<usize>),
}

/// 按模板作用域由内向外查找 v-for 或插槽参数，防止跳到同名组件成员。
fn scoped<'a, 'b>(
    text: &'a str,
    value: &'a str,
    cursor: usize,
    parents: impl Iterator<Item = &'b StartTag<usize>>,
) -> Option<TemplateTarget<'a>> {
    let base = value.as_ptr() as usize - text.as_ptr() as usize;
    if !(base..base + value.len()).contains(&cursor) {
        return None;
    }
    let reference = crate::symbols::expression_at(value, cursor - base)?;
    let names = match reference {
        crate::symbols::Reference::Local(s) => {
            return Some(TemplateTarget::Local(
                base + s.start as usize..base + s.end as usize,
            ));
        }
        crate::symbols::Reference::Member(names) => names,
        crate::symbols::Reference::Object(_, _) => return None,
    };
    for tag in parents {
        for (key, a) in &tag.attributes {
            let Some(raw) = attribute(text.get(a.span.start..a.span.end)?) else {
                continue;
            };
            let params = match key.as_slice() {
                b"v-for" => {
                    let Some((lhs, rhs)) =
                        raw.split_once(" in ").or_else(|| raw.split_once(" of "))
                    else {
                        continue;
                    };
                    if rhs.as_ptr() == value.as_ptr() {
                        continue;
                    }
                    lhs.trim().trim_start_matches('(').trim_end_matches(')')
                }
                b"slot-scope" | b"v-slot" => raw,
                k if k.starts_with(b"#") || k.starts_with(b"v-slot:") => raw,
                _ => continue,
            };
            if let Some(span) = crate::symbols::parameter(params, names.first()?) {
                if names.len() > 1 {
                    // 仅循环的第一个参数代表元素。还原静态数据源，继续查找元素字段。
                    if key.as_slice() != b"v-for" || params.split(',').next()?.trim() != names[0] {
                        return None;
                    }
                    let rhs = raw
                        .split_once(" in ")
                        .or_else(|| raw.split_once(" of "))?
                        .1
                        .trim();
                    let mut path = crate::symbols::collection_path(rhs)?;
                    path.push("[]".into());
                    path.extend_from_slice(&names[1..]);
                    return Some(TemplateTarget::Expression(path));
                }
                let base = params.as_ptr() as usize - text.as_ptr() as usize;
                return Some(TemplateTarget::Local(
                    base + span.start as usize..base + span.end as usize,
                ));
            }
        }
    }
    Some(TemplateTarget::Expression(names))
}

pub(super) struct ScriptBlock {
    pub range: ByteRange<usize>,
    pub ty: SourceType,
    pub setup: bool,
}

/// 模板内静态 ref 的标签、值范围及是否处于 v-for 数组上下文。
pub(super) struct TemplateRef<'a> {
    tag: &'a str,
    value: ByteRange<usize>,
    repeated: bool,
}

/// HTML 解析器会折叠大小写；从原文提取标签，保留 PascalCase 名称和字节位置。
fn tag_at(text: &str, start: usize, length: usize, cursor: usize) -> Option<&str> {
    let end = start.checked_add(length)?;
    (start..end)
        .contains(&cursor)
        .then(|| text.get(start..end))
        .flatten()
}

/// 记录原文坐标，供当前文件和跨组件查询共享。
pub(super) struct Component<'a> {
    target: Option<TemplateTarget<'a>>,
    pub scripts: Vec<ScriptBlock>,
    styles: Vec<ByteRange<usize>>,
    refs: Vec<TemplateRef<'a>>,
    slots: Vec<(&'a str, ByteRange<usize>)>,
}

/// 在未保存的 SFC 中解析模板、脚本和样式区间。
pub(super) fn component(text: &str, cursor: usize) -> Option<Component<'_>> {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut parents: Vec<StartTag<usize>> = Vec::new();
    let mut target = None;
    let mut script_start = None;
    let mut scripts = Vec::new();
    let mut styles = Vec::new();
    let mut refs = Vec::new();
    let mut slots = Vec::new();
    let mut style_start = None;
    for token in Tokenizer::new_with_emitter(text, emitter).flatten() {
        match token {
            Token::StartTag(tag) => {
                if parents.is_empty() && tag.name == b"style" && !tag.self_closing {
                    style_start = Some(tag.span.end)
                }
                if parents.is_empty()
                    && tag.name == b"script"
                    && !tag.self_closing
                    && ![b"src".as_slice(), b"module"]
                        .iter()
                        .any(|k| tag.attributes.contains_key(*k))
                {
                    let lang = tag.attributes.get(b"lang".as_slice()).map(|v| v.as_slice());
                    let ty = match lang {
                        None | Some(b"js") => Some(SourceType::mjs()),
                        Some(b"ts") => Some(SourceType::ts()),
                        Some(b"jsx") => Some(SourceType::jsx()),
                        Some(b"tsx") => Some(SourceType::tsx()),
                        _ => None,
                    };
                    script_start = ty.map(|ty| {
                        (
                            tag.span.end,
                            ty,
                            tag.attributes.contains_key(b"setup".as_slice()),
                        )
                    });
                }
                if tag.name == b"slot"
                    && parents.first().is_some_and(|p| p.name == b"template")
                    && !parents
                        .iter()
                        .chain([&tag])
                        .any(|p| p.attributes.contains_key(b"v-pre".as_slice()))
                    && ![b":name".as_slice(), b"v-bind:name", b"v-bind"]
                        .iter()
                        .any(|key| tag.attributes.contains_key(*key))
                {
                    if let Some(a) = tag.attributes.get(b"name".as_slice()) {
                        if let Some(name) = text.get(a.span.start..a.span.end).and_then(attribute) {
                            let start = name.as_ptr() as usize - text.as_ptr() as usize;
                            slots.push((name, start..start + name.len()))
                        }
                    } else {
                        slots.push(("default", tag.span.start + 1..tag.span.start + 5))
                    }
                }
                if parents.first().is_some_and(|p| p.name == b"template")
                    && let Some(attr) = tag.attributes.get(b"ref".as_slice())
                    && !parents
                        .iter()
                        .chain([&tag])
                        .any(|p| p.attributes.contains_key(b"v-pre".as_slice()))
                    && let Some(value) =
                        text.get(attr.span.start..attr.span.end).and_then(attribute)
                    && let Some(name) =
                        text.get(tag.span.start + 1..tag.span.start + 1 + tag.name.len())
                {
                    let start = value.as_ptr() as usize - text.as_ptr() as usize;
                    refs.push(TemplateRef {
                        tag: name,
                        value: start..start + value.len(),
                        repeated: parents
                            .iter()
                            .chain([&tag])
                            .any(|p| p.attributes.contains_key(b"v-for".as_slice())),
                    });
                }
                if parents.first().is_some_and(|root| root.name == b"template")
                    && (tag.span.start..tag.span.end).contains(&cursor)
                {
                    if parents
                        .iter()
                        .chain([&tag])
                        .any(|p| p.attributes.contains_key(b"v-pre".as_slice()))
                    {
                        return None;
                    }
                    target = Some(
                        if let Some(name) = tag_at(text, tag.span.start + 1, tag.name.len(), cursor)
                        {
                            TemplateTarget::Tag(name)
                        } else {
                            let (key, a) = tag
                                .attributes
                                .iter()
                                .find(|(_, a)| (a.span.start..a.span.end).contains(&cursor))?;
                            let raw = text.get(a.span.start..a.span.end)?;
                            let full = raw.split(|c: char| c == '=' || c.is_whitespace()).next()?;
                            let argument = full
                                .strip_prefix("v-bind:")
                                .or_else(|| full.strip_prefix("v-on:"))
                                .or_else(|| full.strip_prefix([':', '@']))
                                .unwrap_or(full)
                                .split('.')
                                .next()?;
                            let arg_start = argument.as_ptr() as usize - text.as_ptr() as usize;
                            let slot_name = if full == "slot" {
                                attribute(raw)
                            } else {
                                full.strip_prefix("v-slot:")
                                    .or_else(|| full.strip_prefix('#'))
                            }
                            .filter(|n| !n.is_empty() && !n.starts_with('['));
                            if let Some(name) = slot_name
                                && {
                                    let start = name.as_ptr() as usize - text.as_ptr() as usize;
                                    (start..start + name.len()).contains(&cursor)
                                }
                            {
                                let owner = if full == "slot" || tag.name == b"template" {
                                    parents.last()?
                                } else {
                                    &tag
                                };
                                TemplateTarget::Slot(
                                    text.get(
                                        owner.span.start + 1
                                            ..owner.span.start + 1 + owner.name.len(),
                                    )?,
                                    name,
                                )
                            } else if (arg_start..arg_start + argument.len()).contains(&cursor) {
                                let child = text
                                    .get(tag.span.start + 1..tag.span.start + 1 + tag.name.len())?;
                                TemplateTarget::Child(
                                    child,
                                    argument.to_owned(),
                                    full.starts_with('@') || full.starts_with("v-on:"),
                                )
                            } else {
                                let mut value = attribute(raw)?;
                                if key.as_slice() == b"class" {
                                    TemplateTarget::Class(value.split_whitespace().find(
                                        |word| {
                                            let start =
                                                word.as_ptr() as usize - text.as_ptr() as usize;
                                            (start..start + word.len()).contains(&cursor)
                                        },
                                    )?)
                                } else {
                                    if !(key.starts_with(b"v-")
                                        || key.starts_with(b"@")
                                        || key.starts_with(b":"))
                                    {
                                        return None;
                                    }
                                    if key.as_slice() == b"v-for" {
                                        value = value
                                            .split_once(" in ")
                                            .or_else(|| value.split_once(" of "))?
                                            .1
                                    }
                                    if matches!(key.as_slice(), b":class" | b"v-bind:class")
                                        && let Some(class) = crate::styles::bound_class(
                                            value,
                                            cursor.checked_sub(
                                                value.as_ptr() as usize - text.as_ptr() as usize,
                                            )?,
                                        )
                                    {
                                        TemplateTarget::Class(class)
                                    } else {
                                        scoped(
                                            text,
                                            value,
                                            cursor,
                                            std::iter::once(&tag).chain(parents.iter().rev()),
                                        )?
                                    }
                                }
                            }
                        },
                    );
                }
                // HTML 空元素和 Vue 自闭合组件没有对应的结束标签。
                if !tag.self_closing
                    && !matches!(
                        tag.name.as_slice(),
                        b"area"
                            | b"base"
                            | b"br"
                            | b"col"
                            | b"embed"
                            | b"hr"
                            | b"img"
                            | b"input"
                            | b"link"
                            | b"meta"
                            | b"param"
                            | b"source"
                            | b"track"
                            | b"wbr"
                    )
                {
                    parents.push(tag);
                }
            }
            Token::String(token)
                if parents.first().is_some_and(|p| p.name == b"template")
                    && (token.span.start..token.span.end).contains(&cursor)
                    && !parents
                        .iter()
                        .any(|p| p.attributes.contains_key(b"v-pre".as_slice())) =>
            {
                let start = text.get(token.span.start..cursor)?.rfind("{{")? + token.span.start + 2;
                let value = text.get(start..token.span.end)?.split_once("}}")?.0;
                target = scoped(text, value, cursor, parents.iter().rev());
            }
            Token::EndTag(tag) => {
                if parents.len() > 1
                    && parents.first().is_some_and(|p| p.name == b"template")
                    && parents.last().is_some_and(|p| p.name == tag.name)
                    && let Some(name) = tag_at(text, tag.span.start + 2, tag.name.len(), cursor)
                {
                    if parents
                        .iter()
                        .any(|p| p.attributes.contains_key(b"v-pre".as_slice()))
                    {
                        return None;
                    }
                    target = Some(TemplateTarget::Tag(name));
                }
                if tag.name == b"script"
                    && let Some((start, ty, setup)) = script_start.take()
                {
                    if (start..tag.span.start).contains(&cursor) {
                        target = Some(TemplateTarget::Script)
                    }
                    scripts.push(ScriptBlock {
                        range: start..tag.span.start,
                        ty,
                        setup,
                    });
                }
                if tag.name == b"style"
                    && let Some(start) = style_start.take()
                {
                    styles.push(start..tag.span.start)
                }
                if let Some(i) = parents.iter().rposition(|p| p.name == tag.name) {
                    parents.truncate(i);
                }
            }
            _ => {}
        }
    }
    Some(Component {
        target,
        scripts,
        styles,
        refs,
        slots,
    })
}

/// 只选择对象自身、静态命名的属性，不把注释、嵌套对象或计算属性当作方法声明。
pub(super) fn property<'a>(
    obj: &'a ObjectExpression<'a>,
    name: &str,
) -> Option<&'a ObjectProperty<'a>> {
    obj.properties.iter().rev().find_map(|entry| match entry {
        ObjectPropertyKind::ObjectProperty(p)
            if !p.computed && p.key.static_name().as_deref() == Some(name) =>
        {
            Some(&**p)
        }
        _ => None,
    })
}

/// 从默认导出中提取 Options API 配置，事件与组件注册共用同一解析规则。
pub(super) fn options<'a>(program: &'a Program<'a>) -> Option<&'a ObjectExpression<'a>> {
    let export = program.body.iter().find_map(|stmt| match stmt {
        Statement::ExportDefaultDeclaration(export) => export.declaration.as_expression(),
        _ => None,
    })?;
    let options = match export.get_inner_expression() {
        Expression::ObjectExpression(obj) => obj,
        Expression::CallExpression(call) => {
            match &call.callee {
                Expression::Identifier(id) if id.name == "defineComponent" => {}
                Expression::StaticMemberExpression(member)
                    if member.property.name == "extend"
                        && matches!(&member.object, Expression::Identifier(id) if id.name == "Vue") =>
                    {}
                _ => return None,
            }
            let Expression::ObjectExpression(obj) = call.arguments.first()?.as_expression()? else {
                return None;
            };
            obj
        }
        _ => return None,
    };
    Some(options)
}

impl Providers for UniApp {
    /// 仅在 uni-app 根目录或 src 布局下补充定义位置；普通 Vue 工程继续使用自身的语言服务。
    fn definition(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        let Some(cursor) = cursor_byte(&doc.text, at) else {
            return vec![];
        };
        let Some(project) = host::project_of(&doc.path) else {
            return vec![];
        };
        let Some(dir) = ["src/", ""].into_iter().find(|dir| {
            project.exists(&format!("{dir}pages.json")).unwrap_or(false)
                && project
                    .exists(&format!("{dir}manifest.json"))
                    .unwrap_or(false)
        }) else {
            return vec![];
        };
        let local = |r: ByteRange<usize>| Location {
            path: doc.path.clone(),
            range: Range::new(position(&doc.text, r.start), position(&doc.text, r.end)),
        };
        let root = project.root().unwrap_or_default().replace('\\', "/");
        let root = root.trim_end_matches('/');
        let path = doc.path.replace('\\', "/");
        let Some(relative) = path.strip_prefix(root).and_then(|p| p.strip_prefix('/')) else {
            return vec![];
        };
        let resolver = crate::symbols::Resolver {
            project: &project,
            dir,
            root,
            remaining: std::cell::Cell::new(16),
        };
        let (target, scripts, styles, refs) = if doc.language == "vue" {
            let Some(Component {
                target: Some(target),
                scripts,
                styles,
                refs,
                ..
            }) = component(&doc.text, cursor)
            else {
                return vec![];
            };
            (target, scripts, styles, refs)
        } else {
            let Ok(ty) = SourceType::from_path(relative) else {
                return vec![];
            };
            (
                TemplateTarget::Script,
                vec![ScriptBlock {
                    range: 0..doc.text.len(),
                    ty,
                    setup: false,
                }],
                vec![],
                vec![],
            )
        };
        let names = match target {
            TemplateTarget::Local(r) => return vec![local(r)],
            TemplateTarget::Class(name) => {
                return styles
                    .into_iter()
                    .flat_map(|r| {
                        crate::styles::selectors(&doc.text[r.clone()], name)
                            .into_iter()
                            .map(move |s| local(r.start + s.start..r.start + s.end))
                    })
                    .collect();
            }
            TemplateTarget::Slot(owner, name) => {
                let blocks = scripts
                    .iter()
                    .map(|b| (&doc.text[b.range.clone()], b.ty, b.setup));
                let Some(loc) =
                    crate::components::definition(&project, &doc.path, dir, owner, blocks)
                else {
                    return vec![];
                };
                let Some(file) = loc
                    .path
                    .strip_prefix(root)
                    .and_then(|p| p.strip_prefix('/'))
                else {
                    return vec![];
                };
                let Ok(source) = project.read_file(file) else {
                    return vec![];
                };
                let Some(child) = component(&source, usize::MAX) else {
                    return vec![];
                };
                return child
                    .slots
                    .into_iter()
                    .filter(|(n, _)| *n == name)
                    .map(|(_, span)| Location {
                        path: loc.path.clone(),
                        range: Range::new(
                            position(&source, span.start),
                            position(&source, span.end),
                        ),
                    })
                    .collect();
            }
            TemplateTarget::Tag(tag) => {
                let blocks = scripts
                    .iter()
                    .filter_map(|s| Some((doc.text.get(s.range.clone())?, s.ty, s.setup)));
                return crate::components::definition(&project, &doc.path, dir, tag, blocks)
                    .into_iter()
                    .collect();
            }
            TemplateTarget::Child(tag, arg, event) => {
                let blocks = scripts
                    .iter()
                    .map(|b| (&doc.text[b.range.clone()], b.ty, b.setup));
                let Some(loc) =
                    crate::components::definition(&project, &doc.path, dir, tag, blocks)
                else {
                    return vec![];
                };
                let Some(file) = loc
                    .path
                    .strip_prefix(root)
                    .and_then(|p| p.strip_prefix('/'))
                else {
                    return vec![];
                };
                let mut camel = String::new();
                let mut upper = false;
                for c in arg.chars() {
                    if c == '-' {
                        upper = true
                    } else {
                        camel.push(if upper { c.to_ascii_uppercase() } else { c });
                        upper = false
                    }
                }
                return [arg, camel]
                    .iter()
                    .find_map(|name| {
                        resolver.file(file, crate::symbols::Query::Child(name, event), 0)
                    })
                    .and_then(|t| match t {
                        crate::symbols::Target::Other(l) => Some(l),
                        _ => None,
                    })
                    .into_iter()
                    .collect();
            }
            TemplateTarget::Expression(names) => Some(names),
            TemplateTarget::Script => None,
        };
        for block in scripts.iter().rev() {
            let query = match &names {
                Some(names) => crate::symbols::Query::Template(names, block.setup),
                None if block.range.contains(&cursor) => {
                    crate::symbols::Query::Script(cursor - block.range.start)
                }
                None => continue,
            };
            if let Some(found) =
                resolver.lookup(relative, &doc.text[block.range.clone()], block.ty, query, 0)
            {
                return vec![match found {
                    crate::symbols::Target::Here(s) => local(
                        block.range.start + s.start as usize..block.range.start + s.end as usize,
                    ),
                    crate::symbols::Target::TemplateRef(path) => {
                        let mut targets = Vec::new();
                        for r in refs
                            .iter()
                            .filter(|r| doc.text.get(r.value.clone()) == Some(path[0].as_str()))
                        {
                            if path.len() == 1 {
                                targets.push(local(r.value.clone()));
                                continue;
                            }
                            if r.repeated {
                                continue;
                            }
                            let blocks = scripts
                                .iter()
                                .map(|b| (&doc.text[b.range.clone()], b.ty, b.setup));
                            if let Some(component) = crate::components::definition(
                                &project, &doc.path, dir, r.tag, blocks,
                            ) && let Some(file) = component
                                .path
                                .strip_prefix(root)
                                .and_then(|p| p.strip_prefix('/'))
                                && let Some(crate::symbols::Target::Other(member)) = resolver.file(
                                    file,
                                    crate::symbols::Query::Exposed(&path[1..]),
                                    0,
                                )
                                && !targets.contains(&member)
                            {
                                targets.push(member)
                            }
                        }
                        return targets;
                    }
                    crate::symbols::Target::Other(loc) => loc,
                }];
            }
        }
        vec![]
    }
}
