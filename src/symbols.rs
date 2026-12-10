//! 使用相同的 JavaScript/TypeScript 语法树和词法作用域解析模板与脚本中的名字。
use crate::{
    components::local_file,
    events::{options, position, property},
};
use openidea_plugin::{Location, Project, Range};
use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::*};
use oxc_parser::Parser;
use oxc_semantic::{Semantic, SemanticBuilder};
use oxc_span::{GetSpan, SourceType, Span};
use std::cell::Cell;

pub(super) enum Reference {
    Local(Span),
    Object(Span, Vec<String>),
    Member(Vec<String>),
}
#[derive(Clone, Copy)]
pub(super) enum Query<'a> {
    Script(usize),
    Template(&'a [String], bool),
    Export(&'a str, &'a [String]),
    TypeExport(&'a str, &'a [String]),
    Child(&'a str, bool),
    Mixin(&'a [String]),
    Exposed(&'a [String]),
}
pub(super) enum Target {
    Here(Span),
    Other(Location),
    TemplateRef(Vec<String>),
}
pub(super) struct Resolver<'a> {
    pub project: &'a Project,
    pub dir: &'a str,
    pub root: &'a str,
    pub remaining: Cell<u8>,
}

/// 读取静态成员路径；运行时下标和任意函数的返回对象不能按同名字段猜测。
fn chain(expr: &Expression<'_>, names: &mut Vec<String>) -> Option<()> {
    match expr.get_inner_expression() {
        Expression::Identifier(id) => names.push(id.name.to_string()),
        Expression::ThisExpression(_) => names.push("this".into()),
        Expression::StaticMemberExpression(member) => {
            chain(&member.object, names)?;
            names.push(member.property.name.to_string())
        }
        _ => return None,
    }
    Some(())
}

/// v-for 的数据源只跟踪明确的名字或成员链，以便定位元素上的字段。
pub(super) fn collection_path(text: &str) -> Option<Vec<String>> {
    let arena = Allocator::default();
    let expr = Parser::new(&arena, text, SourceType::ts())
        .parse_expression()
        .ok()?;
    let mut names = Vec::new();
    chain(&expr, &mut names)?;
    Some(names)
}

/// 从窄到宽匹配光标处的名称。字符串中的普通文本不会产生标识符节点。
fn reference(semantic: &Semantic<'_>, at: usize) -> Option<Reference> {
    let hits = |span: Span| (span.start as usize..span.end as usize).contains(&at);
    for node in semantic.nodes().iter() {
        match node.kind() {
            AstKind::IdentifierReference(id) if hits(id.span) => {
                let symbol = id
                    .reference_id
                    .get()
                    .and_then(|r| semantic.scoping().get_reference(r).symbol_id());
                return Some(match symbol {
                    Some(id) => Reference::Local(semantic.scoping().symbol_span(id)),
                    None => Reference::Member(vec![id.name.to_string()]),
                });
            }
            AstKind::StaticMemberExpression(member) if hits(member.property.span) => {
                let mut names = Vec::new();
                chain(&member.object, &mut names)?;
                names.push(member.property.name.to_string());
                let mut root = &member.object;
                while let Expression::StaticMemberExpression(m) = root.get_inner_expression() {
                    root = &m.object
                }
                if let Expression::Identifier(id) = root.get_inner_expression()
                    && let Some(symbol) = id
                        .reference_id
                        .get()
                        .and_then(|r| semantic.scoping().get_reference(r).symbol_id())
                {
                    return Some(Reference::Object(
                        semantic.scoping().symbol_span(symbol),
                        names,
                    ));
                }
                return Some(Reference::Member(names));
            }
            _ => {}
        }
    }
    None
}

/// 模板表达式使用独立作用域；箭头函数参数等局部声明保留其表达式内坐标。
pub(super) fn expression_at(source: &str, at: usize) -> Option<Reference> {
    let arena = Allocator::default();
    let wrapped = format!("({})", source.trim_end().trim_end_matches(';'));
    let parsed = Parser::new(&arena, &wrapped, SourceType::ts()).parse();
    let (program, shift) = if parsed.errors.is_empty() {
        (parsed.program, 1)
    } else {
        let statements = Parser::new(&arena, source, SourceType::ts()).parse();
        if !statements.errors.is_empty() {
            return None;
        }
        (statements.program, 0)
    };
    let semantic = SemanticBuilder::new().build(&program).semantic;
    match reference(&semantic, at + shift) {
        Some(Reference::Object(_, _)) => None,
        Some(Reference::Local(s)) => Some(Reference::Local(Span::new(
            s.start - shift as u32,
            s.end - shift as u32,
        ))),
        other => other,
    }
}

/// 使用形参语法解析循环和插槽解构，区分对象键和实际引入的名字。
pub(super) fn parameter(source: &str, name: &str) -> Option<Span> {
    let wrapped = format!("({source})=>0");
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, &wrapped, SourceType::mjs()).parse();
    if !parsed.errors.is_empty() {
        return None;
    }
    let semantic = SemanticBuilder::new().build(&parsed.program).semantic;
    semantic.nodes().iter().find_map(|n| match n.kind() {
        AstKind::BindingIdentifier(id) if id.name == name => {
            Some(Span::new(id.span.start - 1, id.span.end - 1))
        }
        _ => None,
    })
}

/// 沿对象字面量的静态属性取得声明，支持 data 和 reactive 中的嵌套对象。
fn object_key(obj: &ObjectExpression<'_>, names: &[String]) -> Option<Span> {
    let (name, tail) = names.split_first()?;
    let p = property(obj, name)?;
    if tail.is_empty() {
        return Some(p.key.span());
    }
    value_key(&p.value, tail)
}

/// 展开直接声明的对象以及常见的 Vue 响应式包装。
fn value_key(value: &Expression<'_>, names: &[String]) -> Option<Span> {
    match value.get_inner_expression() {
        Expression::ArrayExpression(array) if names.first().is_some_and(|n| n == "[]") => array
            .elements
            .iter()
            .filter_map(|e| e.as_expression())
            .find_map(|v| value_key(v, &names[1..])),
        Expression::CallExpression(call)
            if names.first().is_some_and(|n| n == "[]")
                && matches!(&call.callee,Expression::StaticMemberExpression(m) if m.property.name=="map") =>
        {
            value_key(
                returned(call.arguments.first()?.as_expression()?)?,
                &names[1..],
            )
        }
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) => {
            value_key(returned(value)?, names)
        }
        Expression::ObjectExpression(obj) => object_key(obj, names),
        Expression::CallExpression(call) if matches!(&call.callee,Expression::Identifier(id) if matches!(id.name.as_str(),"ref"|"reactive"|"readonly"|"shallowRef"|"shallowReactive")) => {
            value_key(call.arguments.first()?.as_expression()?, names)
        }
        _ => None,
    }
}

/// 只检查当前函数直接返回的对象，不将内部回调的 return 当作组件字段。
fn returned<'a>(value: &'a Expression<'a>) -> Option<&'a Expression<'a>> {
    let body = match value {
        Expression::FunctionExpression(f) => f.body.as_ref()?,
        Expression::ArrowFunctionExpression(f) => &f.body,
        _ => return None,
    };
    body.statements.iter().find_map(|s|match s{
        Statement::ReturnStatement(ret)=>ret.argument.as_ref(),
        Statement::ExpressionStatement(expr) if matches!(value,Expression::ArrowFunctionExpression(f) if f.expression)=>Some(&expr.expression),
        _=>None,
    })
}

/// 支持对象形式及 Vue 允许的字符串数组形式的属性和注入项。
fn declared(value: &Expression<'_>, names: &[String]) -> Option<Span> {
    if let Expression::ArrayExpression(array) = value.get_inner_expression() {
        if names.len() != 1 {
            return None;
        }
        return array
            .elements
            .iter()
            .find_map(|e| match e.as_expression()? {
                Expression::StringLiteral(s) if s.value.as_str() == names[0] => Some(s.span),
                _ => None,
            });
    }
    value_key(value, names)
}

/// 从 Vue 的默认值包装中取出 defineProps 调用。
fn props_call<'a>(expr: &'a Expression<'a>) -> Option<&'a CallExpression<'a>> {
    let Expression::CallExpression(c) = expr.get_inner_expression() else {
        return None;
    };
    match &c.callee {
        Expression::Identifier(i) if i.name == "withDefaults" => {
            props_call(c.arguments.first()?.as_expression()?)
        }
        Expression::Identifier(i) if i.name == "defineProps" => Some(c),
        _ => None,
    }
}

/// 条件分支合并后可能构不成 JS（如两个无逗号的 default）。仅保留公共代码，并维持原始字节位置。
fn common_script(text: &str) -> Option<String> {
    let mut level = 0usize;
    let mut found = false;
    let mut result = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let directive = line
            .trim()
            .strip_prefix("//")
            .map(str::trim_start)
            .and_then(|s| s.split_whitespace().next());
        let opening = matches!(directive, Some("#ifdef" | "#ifndef"));
        let closing = directive == Some("#endif");
        if opening {
            found = true;
            level += 1
        }
        if level > 0 {
            for b in line.bytes() {
                result.push(if matches!(b, b'\r' | b'\n') {
                    b as char
                } else {
                    ' '
                })
            }
        } else {
            result.push_str(line)
        }
        if closing {
            level = level.checked_sub(1)?
        }
    }
    (found && level == 0).then_some(result)
}

/// 从 Vuex 显式导入的映射函数定位组件公开的名字，包括数组、别名与命名空间参数。
fn mapped_option(
    program: &Program<'_>,
    obj: &ObjectExpression<'_>,
    group: &str,
    name: &str,
) -> Option<Span> {
    for entry in obj.properties.iter().rev() {
        let ObjectPropertyKind::SpreadProperty(spread) = entry else {
            continue;
        };
        let Expression::CallExpression(call) = &spread.argument else {
            continue;
        };
        let Expression::Identifier(id) = &call.callee else {
            continue;
        };
        if !program.body.iter().any(|stmt| matches!(stmt,Statement::ImportDeclaration(i) if i.source.value=="vuex"
            && i.specifiers.iter().flatten().any(|spec|matches!(spec,ImportDeclarationSpecifier::ImportSpecifier(s)
                if s.local.name==id.name && matches!((group,s.imported.name().as_str()),("computed","mapGetters"|"mapState")|("methods","mapActions"|"mapMutations")))))){continue}
        if let Some(arg) = call.arguments.last().and_then(|a| a.as_expression())
            && let Some(span) = declared(arg, &[name.to_owned()])
        {
            return Some(span);
        }
    }
    None
}

impl Resolver<'_> {
    /// 查找类型属性，按嵌套类型继续追踪点选的字段。
    fn type_members(
        &self,
        doc: &str,
        program: &Program<'_>,
        members: &[TSSignature<'_>],
        names: &[String],
        depth: u8,
    ) -> Option<Target> {
        let (name, tail) = names.split_first()?;
        for m in members {
            let TSSignature::TSPropertySignature(p) = m else {
                continue;
            };
            if p.computed || p.key.static_name().as_deref() != Some(name) {
                continue;
            }
            if tail.is_empty() {
                return Some(Target::Here(p.key.span()));
            }
            return self.type_key(
                doc,
                program,
                &p.type_annotation.as_ref()?.type_annotation,
                tail,
                depth + 1,
            );
        }
        None
    }

    /// 解析本文件内的接口、别名、数组、交叉类型，以及工程模块导入的类型。
    fn type_key(
        &self,
        doc: &str,
        program: &Program<'_>,
        ty: &TSType<'_>,
        names: &[String],
        depth: u8,
    ) -> Option<Target> {
        if depth > 12 {
            return None;
        }
        match ty {
            TSType::TSTypeLiteral(l) => self.type_members(doc, program, &l.members, names, depth),
            TSType::TSArrayType(a) if names.first().is_some_and(|n| n == "[]") => {
                self.type_key(doc, program, &a.element_type, &names[1..], depth + 1)
            }
            TSType::TSIntersectionType(i) => i
                .types
                .iter()
                .find_map(|t| self.type_key(doc, program, t, names, depth + 1)),
            TSType::TSTypeReference(r) => {
                let TSTypeName::IdentifierReference(id) = &r.type_name else {
                    return None;
                };
                for stmt in &program.body {
                    match stmt {
                        Statement::TSInterfaceDeclaration(i) if i.id.name == id.name => {
                            return self.type_members(doc, program, &i.body.body, names, depth);
                        }
                        Statement::TSTypeAliasDeclaration(t) if t.id.name == id.name => {
                            return self.type_key(
                                doc,
                                program,
                                &t.type_annotation,
                                names,
                                depth + 1,
                            );
                        }
                        Statement::ImportDeclaration(i) => {
                            for spec in i.specifiers.iter().flatten() {
                                let exported = match spec {
                                    ImportDeclarationSpecifier::ImportSpecifier(s)
                                        if s.local.name == id.name =>
                                    {
                                        s.imported.name().as_str()
                                    }
                                    ImportDeclarationSpecifier::ImportDefaultSpecifier(s)
                                        if s.local.name == id.name =>
                                    {
                                        "default"
                                    }
                                    _ => continue,
                                };
                                return self.external(
                                    doc,
                                    &i.source.value,
                                    Query::TypeExport(exported, names),
                                    depth,
                                );
                            }
                        }
                        Statement::ExportNamedDeclaration(e) => match &e.declaration {
                            Some(Declaration::TSInterfaceDeclaration(i))
                                if i.id.name == id.name =>
                            {
                                return self.type_members(doc, program, &i.body.body, names, depth);
                            }
                            Some(Declaration::TSTypeAliasDeclaration(t))
                                if t.id.name == id.name =>
                            {
                                return self.type_key(
                                    doc,
                                    program,
                                    &t.type_annotation,
                                    names,
                                    depth + 1,
                                );
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// props 和 emits 共用运行时声明和 TS 类型参数的查找规则。
    fn macro_key(
        &self,
        doc: &str,
        program: &Program<'_>,
        call: &CallExpression<'_>,
        names: &[String],
        depth: u8,
    ) -> Option<Target> {
        if let Some(arg) = call.arguments.first() {
            return declared(arg.as_expression()?, names).map(Target::Here);
        }
        self.type_key(
            doc,
            program,
            call.type_arguments.as_ref()?.params.first()?,
            names,
            depth,
        )
    }

    /// 读取当前工程内的模块并转换其字节范围，限制循环导入带来的工作量。
    fn external(&self, doc: &str, source: &str, query: Query<'_>, depth: u8) -> Option<Target> {
        let budget = self.remaining.get().checked_sub(1)?;
        self.remaining.set(budget);
        let path = local_file(self.project, doc, self.dir, source)?;
        self.file(&path, query, depth)
    }

    /// 外部 SFC 按各自的脚本块定位；偏移量始终映射回目标文件的原文。
    pub fn file(&self, path: &str, query: Query<'_>, depth: u8) -> Option<Target> {
        let absolute = format!("{}/{}", self.root, path);
        if path.ends_with(".vue") || path.ends_with(".nvue") {
            if matches!(query, Query::Export("default", [])) {
                return Some(Target::Other(Location {
                    path: absolute,
                    range: Range::default(),
                }));
            }
            let text = self.project.read_file(path).ok()?;
            let blocks = crate::events::component(&text, usize::MAX)?.scripts;
            for b in blocks {
                let block_query = match query {
                    Query::Exposed(names) if !b.setup => Query::Mixin(names),
                    _ => query,
                };
                match self.lookup(path, &text[b.range.clone()], b.ty, block_query, depth + 1) {
                    Some(Target::Here(s)) => {
                        return Some(Target::Other(Location {
                            path: absolute,
                            range: Range::new(
                                position(&text, b.range.start + s.start as usize),
                                position(&text, b.range.start + s.end as usize),
                            ),
                        }));
                    }
                    Some(t) => return Some(t),
                    None => {}
                }
            }
            return None;
        }
        let text = self.project.read_file(&path).ok()?;
        let ty = SourceType::from_path(&path).ok()?;
        match self.lookup(&path, &text, ty, query, depth + 1)? {
            Target::Here(s) => Some(Target::Other(Location {
                path: absolute,
                range: Range::new(
                    position(&text, s.start as usize),
                    position(&text, s.end as usize),
                ),
            })),
            other => Some(other),
        }
    }

    /// 沿词法绑定读取变量初值或导入模块；局部变量遮蔽同名导入时优先绑定局部变量。
    fn bound(
        &self,
        doc: &str,
        program: &Program<'_>,
        semantic: &Semantic<'_>,
        span: Span,
        tail: &[String],
        depth: u8,
    ) -> Option<Target> {
        if depth > 10 {
            return None;
        }
        for stmt in &program.body {
            let Statement::ImportDeclaration(i) = stmt else {
                continue;
            };
            for spec in i.specifiers.iter().flatten() {
                let (name, rest) = match spec {
                    ImportDeclarationSpecifier::ImportSpecifier(s) if s.local.span == span => {
                        (s.imported.name().as_str(), tail)
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(s)
                        if s.local.span == span =>
                    {
                        ("default", tail)
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(s)
                        if s.local.span == span && !tail.is_empty() =>
                    {
                        (tail[0].as_str(), &tail[1..])
                    }
                    _ => continue,
                };
                return self
                    .external(doc, &i.source.value, Query::Export(name, rest), depth)
                    .or_else(|| tail.is_empty().then_some(Target::Here(span)));
            }
        }
        if tail.is_empty() {
            return Some(Target::Here(span));
        }
        for node in semantic.nodes().iter() {
            if let AstKind::VariableDeclarator(v) = node.kind()
                && v.id
                    .get_binding_identifier()
                    .is_some_and(|id| id.span == span)
            {
                return self.value_member(
                    doc,
                    program,
                    semantic,
                    v.init.as_ref()?,
                    tail,
                    depth + 1,
                );
            }
        }
        None
    }

    /// 展开静态导出的对象、属性别名和简写，使方法定位到实现而非出口列表。
    fn value_member(
        &self,
        doc: &str,
        program: &Program<'_>,
        semantic: &Semantic<'_>,
        value: &Expression<'_>,
        tail: &[String],
        depth: u8,
    ) -> Option<Target> {
        if depth > 10 {
            return None;
        }
        let value = value.get_inner_expression();
        if let Expression::Identifier(id) = value {
            let symbol = semantic
                .scoping()
                .get_reference(id.reference_id.get()?)
                .symbol_id()?;
            return self.bound(
                doc,
                program,
                semantic,
                semantic.scoping().symbol_span(symbol),
                tail,
                depth,
            );
        }
        let (head, rest) = tail.split_first()?;
        if let Expression::ObjectExpression(obj) = value {
            let p = property(obj, head)?;
            if rest.is_empty() && !matches!(p.value, Expression::Identifier(_)) {
                return Some(Target::Here(p.key.span()));
            }
            return self.value_member(doc, program, semantic, &p.value, rest, depth + 1);
        }
        // Vuex 的 store.state / store.getters 公开构造参数中对应的静态成员。
        if matches!(head.as_str(),"state"|"getters") && let Expression::NewExpression(new)=value
            && let Expression::StaticMemberExpression(member)=&new.callee && member.property.name=="Store"
            && let Expression::Identifier(id)=&member.object
            && let Some(symbol)=id.reference_id.get().and_then(|r|semantic.scoping().get_reference(r).symbol_id())
            && program.body.iter().any(|s|matches!(s,Statement::ImportDeclaration(i) if i.source.value=="vuex" &&
                i.specifiers.iter().flatten().any(|s|matches!(s,ImportDeclarationSpecifier::ImportDefaultSpecifier(d) if d.local.symbol_id.get()==Some(symbol)))))
            && let Some(value)=new.arguments.first().and_then(|a|a.as_expression()){
            return self.value_member(doc,program,semantic,value,tail,depth+1)
        }
        props_call(value)
            .and_then(|c| self.macro_key(doc, program, c, tail, depth))
            .or_else(|| value_key(value, tail).map(Target::Here))
    }

    /// 根据公开导出、模板可见成员或脚本词法作用域查询声明，所有宿主调用均为只读。
    pub fn lookup(
        &self,
        doc: &str,
        text: &str,
        ty: SourceType,
        query: Query<'_>,
        depth: u8,
    ) -> Option<Target> {
        if depth > 8 {
            return None;
        }
        let arena = Allocator::default();
        let parsed = Parser::new(&arena, text, ty).parse();
        let common;
        let program = if !parsed.errors.is_empty()
            && text.contains("#endif")
            && let Some(masked) = common_script(text)
        {
            common = masked;
            let retry = Parser::new(&arena, &common, ty).parse();
            if retry.errors.is_empty() {
                retry.program
            } else {
                parsed.program
            }
        } else {
            parsed.program
        };
        let semantic = SemanticBuilder::new().build(&program).semantic;
        let scoping = semantic.scoping();
        let root_binding = |name: &str| {
            scoping
                .get_root_binding(name)
                .map(|id| scoping.symbol_span(id))
        };
        let locals;
        let child_names;
        let (names, setup) = match query {
            Query::Exposed(names) => {
                for stmt in &program.body {
                    let Statement::ExpressionStatement(e) = stmt else {
                        continue;
                    };
                    if let Expression::CallExpression(call) = e.expression.get_inner_expression()
                        && matches!(&call.callee,Expression::Identifier(id) if id.name=="defineExpose" && root_binding("defineExpose").is_none())
                        && let Some(value) = call.arguments.first().and_then(|a| a.as_expression())
                    {
                        return self.value_member(doc, &program, &semantic, value, names, depth);
                    }
                }
                return None;
            }
            Query::Child(name, event) => {
                let names = [name.to_owned()];
                if let Some(p) = options(&program)
                    .and_then(|o| property(o, if event { "emits" } else { "props" }))
                    && let Some(span) = declared(&p.value, &names)
                {
                    return Some(Target::Here(span));
                }
                for node in semantic.nodes().iter() {
                    if let AstKind::CallExpression(c) = node.kind()
                        && matches!(&c.callee,Expression::Identifier(i) if i.name.as_str()==if event{"defineEmits"}else{"defineProps"})
                        && let Some(target) = self.macro_key(doc, &program, c, &names, depth)
                    {
                        return Some(target);
                    }
                }
                child_names = names;
                (&child_names[..], false)
            }
            Query::TypeExport(request, names) => {
                for stmt in &program.body {
                    match stmt {
                        Statement::ExportNamedDeclaration(e) => {
                            match &e.declaration {
                                Some(Declaration::TSInterfaceDeclaration(i))
                                    if i.id.name == request =>
                                {
                                    return self.type_members(
                                        doc,
                                        &program,
                                        &i.body.body,
                                        names,
                                        depth,
                                    );
                                }
                                Some(Declaration::TSTypeAliasDeclaration(t))
                                    if t.id.name == request =>
                                {
                                    return self.type_key(
                                        doc,
                                        &program,
                                        &t.type_annotation,
                                        names,
                                        depth + 1,
                                    );
                                }
                                _ => {}
                            }
                            if let Some(spec) =
                                e.specifiers.iter().find(|s| s.exported.name() == request)
                                && let Some(src) = &e.source
                            {
                                return self.external(
                                    doc,
                                    &src.value,
                                    Query::TypeExport(&spec.local.name(), names),
                                    depth,
                                );
                            }
                        }
                        Statement::ExportDefaultDeclaration(e) if request == "default" => {
                            if let ExportDefaultDeclarationKind::TSInterfaceDeclaration(i) =
                                &e.declaration
                            {
                                return self.type_members(
                                    doc,
                                    &program,
                                    &i.body.body,
                                    names,
                                    depth,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                return None;
            }
            Query::Export(request, tail) => {
                for stmt in &program.body {
                    match stmt {
                        Statement::ExportNamedDeclaration(e) => {
                            if let Some(decl) = &e.declaration
                                && let Some(s) = root_binding(request)
                                && decl.span().contains_inclusive(s)
                            {
                                return self.bound(doc, &program, &semantic, s, tail, depth);
                            }
                            if let Some(spec) =
                                e.specifiers.iter().find(|s| s.exported.name() == request)
                            {
                                let local = spec.local.name();
                                return if let Some(src) = &e.source {
                                    self.external(
                                        doc,
                                        &src.value,
                                        Query::Export(&local, tail),
                                        depth,
                                    )
                                } else {
                                    self.bound(
                                        doc,
                                        &program,
                                        &semantic,
                                        root_binding(&local)?,
                                        tail,
                                        depth,
                                    )
                                };
                            }
                        }
                        Statement::ExportDefaultDeclaration(e) if request == "default" => {
                            if !tail.is_empty() {
                                return self.value_member(
                                    doc,
                                    &program,
                                    &semantic,
                                    e.declaration.as_expression()?,
                                    tail,
                                    depth,
                                );
                            }
                            let span = match &e.declaration {
                                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                                    f.id.as_ref().map(|i| i.span).unwrap_or(f.span)
                                }
                                ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                                    c.id.as_ref().map(|i| i.span).unwrap_or(c.span)
                                }
                                ExportDefaultDeclarationKind::Identifier(id) => {
                                    return self.bound(
                                        doc,
                                        &program,
                                        &semantic,
                                        root_binding(&id.name)?,
                                        tail,
                                        depth,
                                    );
                                }
                                value => value.span(),
                            };
                            return Some(Target::Here(span));
                        }
                        _ => {}
                    }
                }
                for stmt in &program.body {
                    if let Statement::ExportAllDeclaration(e) = stmt
                        && request != "default"
                        && e.exported.is_none()
                        && let Some(t) =
                            self.external(doc, &e.source.value, Query::Export(request, tail), depth)
                    {
                        return Some(t);
                    }
                }
                return None;
            }
            Query::Script(at) => {
                // 模块路径是解析器确认的 import/export 字符串；普通字符串不提供路径跳转。
                for stmt in &program.body {
                    let source = match stmt {
                        Statement::ImportDeclaration(i) => Some(&i.source),
                        Statement::ExportNamedDeclaration(e) => e.source.as_ref(),
                        Statement::ExportAllDeclaration(e) => Some(&e.source),
                        _ => None,
                    };
                    if let Some(src) = source
                        && (src.span.start as usize + 1..src.span.end as usize - 1).contains(&at)
                    {
                        let path = local_file(self.project, doc, self.dir, &src.value)?;
                        return Some(Target::Other(Location {
                            path: format!("{}/{}", self.root, path),
                            range: Range::default(),
                        }));
                    }
                }
                match reference(&semantic, at)? {
                    Reference::Local(s) => {
                        return self.bound(doc, &program, &semantic, s, &[], depth);
                    }
                    Reference::Object(span, names) => {
                        return self.bound(doc, &program, &semantic, span, &names[1..], depth);
                    }
                    Reference::Member(n) if n.first().is_some_and(|h| h == "this") => {
                        locals = n;
                        (&locals[..], false)
                    }
                    _ => return None,
                }
            }
            Query::Template(names, setup) => (names, setup),
            Query::Mixin(names) => (names, false),
        };
        let instance = names.first().is_some_and(|n| n == "this");
        let names = if instance { &names[1..] } else { names };
        let (head, tail) = names.split_first()?;
        if head == "$refs"
            && !tail.is_empty()
            && !matches!(query, Query::Child(..) | Query::Mixin(_))
        {
            return Some(Target::TemplateRef(tail.to_vec()));
        }
        if setup && !instance {
            if let Some(span) = root_binding(head) {
                return self.bound(doc, &program, &semantic, span, tail, depth);
            }
            for node in semantic.nodes().iter() {
                if let AstKind::CallExpression(call) = node.kind()
                    && matches!(&call.callee,Expression::Identifier(id) if id.name=="defineProps")
                    && let Some(target) = self.macro_key(doc, &program, call, names, depth)
                {
                    return Some(target);
                }
            }
        }
        let opts = options(&program)?;
        for group in ["methods", "computed", "setup", "data", "props", "inject"] {
            if matches!(query, Query::Child(..)) {
                break;
            }
            let Some(p) = property(opts, group) else {
                continue;
            };
            let value = if matches!(group, "setup" | "data") {
                returned(&p.value).unwrap_or(&p.value)
            } else {
                &p.value
            };
            if tail.is_empty()
                && let Expression::ObjectExpression(o) = value
                && let Some(span) = mapped_option(&program, o, group, head)
            {
                return Some(Target::Here(span));
            }
            if let Some(span) = declared(value, names) {
                // setup 的简写返回值直接指向局部变量或导入，而非 return 的重复名字。
                if group == "setup"
                    && let Some(Reference::Local(s)) = reference(&semantic, span.start as usize)
                {
                    return self.bound(doc, &program, &semantic, s, &[], depth);
                }
                return Some(Target::Here(span));
            }
        }
        let mut inherited = Vec::new();
        if let Some(p) = property(opts, "mixins")
            && let Expression::ArrayExpression(a) = &p.value
        {
            inherited.extend(a.elements.iter().rev().filter_map(|e| e.as_expression()));
        }
        inherited.extend(property(opts, "extends").map(|p| &p.value));
        for expr in inherited {
            let Expression::Identifier(id) = expr else {
                continue;
            };
            for stmt in &program.body {
                let Statement::ImportDeclaration(i) = stmt else {
                    continue;
                };
                if i.specifiers.iter().flatten().any(|s|matches!(s,ImportDeclarationSpecifier::ImportDefaultSpecifier(s) if s.local.name==id.name)){
                    if let Some(t)=self.external(doc,&i.source.value,if matches!(query,Query::Child(..)){query}else{Query::Mixin(names)},depth){return Some(t)}
                }
            }
        }
        None
    }
}
