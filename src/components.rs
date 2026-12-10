//! 把模板中的组件标签解析到工程内实际存在的 Vue 单文件组件。
use crate::events::{options, property};
use openidea_plugin::{Location, Project, Range};
use oxc_allocator::Allocator;
use oxc_ast::{
    AstKind,
    ast::{Expression, ImportDeclarationSpecifier, Statement},
};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use std::collections::{HashMap, HashSet};

/// 按源码目录解析 @/，按当前文件解析 ./ 和 ../；规范化后仅以工程内相对路径查询宿主。
pub(super) fn local_file(project: &Project, doc: &str, dir: &str, source: &str) -> Option<String> {
    if source.contains(['\\', ':', '\0', '?', '#']) {
        return None;
    }
    let (base, path) = if let Some(path) = source.strip_prefix("@/") {
        (dir.trim_end_matches('/'), path)
    } else if source.starts_with("./") || source.starts_with("../") {
        (
            doc.rsplit_once('/').map_or("", |(parent, _)| parent),
            source,
        )
    } else {
        return None;
    };
    let mut parts: Vec<_> = base.split('/').filter(|s| !s.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop()?;
            }
            "" => return None,
            name => parts.push(name),
        }
    }
    let path = parts.join("/");
    let extensions = ["js", "ts", "vue", "nvue", "mjs", "jsx", "tsx", "mts"];
    if path.rsplit('/').next()?.contains('.') {
        return extensions
            .contains(&path.rsplit_once('.')?.1)
            .then(|| project.exists(&path).ok()?.then_some(path))
            .flatten();
    }
    for base in [&path, &format!("{path}/index")] {
        for ext in extensions {
            let candidate = format!("{base}.{ext}");
            if project.exists(&candidate).unwrap_or(false) {
                return Some(candidate);
            }
        }
    }
    None
}

/// 读取当前模板的注册项及对应的默认导入；只有 script setup 中的导入可以直接作为标签。
pub(super) fn definition<'a>(
    project: &Project,
    doc: &str,
    dir: &str,
    tag: &str,
    scripts: impl Iterator<Item = (&'a str, SourceType, bool)>,
) -> Option<Location> {
    let root = project.root().ok()?.replace('\\', "/");
    let root = root.trim_end_matches('/');
    let doc = doc.replace('\\', "/");
    let relative = doc.strip_prefix(root)?.strip_prefix('/')?;
    let location = |path: String| Location {
        path: format!("{root}/{path}"),
        range: Range::default(),
    };

    // Vue 按原名、camelCase 和 PascalCase 的顺序查找注册项。
    let mut camel = String::new();
    let mut upper = false;
    for c in tag.chars() {
        if c == '-' {
            upper = true;
            continue;
        }
        camel.push(if upper { c.to_ascii_uppercase() } else { c });
        upper = false;
    }
    let mut pascal = camel.clone();
    if let Some(first) = pascal.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let names = [tag, camel.as_str(), pascal.as_str()];
    for (text, ty, setup) in scripts {
        let arena = Allocator::default();
        let program = Parser::new(&arena, text, ty).parse().program;
        let registered;
        let bindings = if setup {
            names.as_slice()
        } else {
            let Some(components) = options(&program).and_then(|obj| property(obj, "components"))
            else {
                continue;
            };
            let Expression::ObjectExpression(obj) = &components.value else {
                return None;
            };
            let Some(entry) = names.iter().find_map(|name| property(obj, name)) else {
                continue;
            };
            let Expression::Identifier(local) = &entry.value else {
                return None;
            };
            registered = [local.name.as_str()];
            &registered[..]
        };
        for stmt in &program.body {
            let Statement::ImportDeclaration(import) = stmt else {
                continue;
            };
            if import.import_kind.is_type() {
                continue;
            }
            if import.specifiers.iter().flatten().any(|s| matches!(s,
                ImportDeclarationSpecifier::ImportDefaultSpecifier(s) if bindings.contains(&s.local.name.as_str()))) {
                return local_file(project,relative,dir,import.source.value.as_str()).map(location);
            }
        }
        if !setup {
            return None;
        }
    }

    // 显式注册优先，其次读取当前工程的 easycom 规则。
    if !tag
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return None;
    }
    easycom_file(project, relative, dir, tag)
        .or_else(|| global_component(project, dir, &names))
        .map(location)
}

/// easycom 在构建时会导入到页面，优先于应用级注册。
fn easycom_file(project: &Project, relative: &str, dir: &str, tag: &str) -> Option<String> {
    let candidates = [
        format!("{dir}components/{tag}/{tag}.vue"),
        format!("{dir}uni_modules/{tag}/components/{tag}/{tag}.vue"),
    ];
    let config = project.read_file(&format!("{dir}pages.json")).ok()?;
    let Some(jsonc_parser::JsonValue::Object(pages)) =
        jsonc_parser::parse_to_value(config.trim_start_matches('\u{feff}'), &Default::default())
            .ok()?
    else {
        return None;
    };
    if let Some(easycom) = pages.get_object("easycom") {
        if let Some(custom) = easycom.get_object("custom") {
            // 遵循声明顺序，匹配到的自定义位置优先于约定目录。
            for (pattern, target) in custom.clone() {
                let jsonc_parser::JsonValue::String(replacement) = target else {
                    continue;
                };
                let re = regex_lite::RegexBuilder::new(&pattern)
                    .size_limit(128 * 1024)
                    .build()
                    .ok()?;
                if re.is_match(tag) {
                    let source = re.replace(tag, replacement.as_ref());
                    let normalized = if source.starts_with("@/") {
                        source.into_owned()
                    } else {
                        format!("@/{}", source.strip_prefix("./").unwrap_or(&source))
                    };
                    return local_file(project, relative, dir, &normalized);
                }
            }
        }
        if easycom.get_boolean("autoscan") == Some(false) {
            return None;
        }
    }
    if let Some(path) = candidates
        .into_iter()
        .find(|p| project.exists(p).unwrap_or(false))
    {
        return Some(path);
    }
    if !project
        .exists(&format!("{dir}uni_modules"))
        .unwrap_or(false)
    {
        return None;
    }
    // 一个模块可以同时提供多个组件，例如表单和表单项。限制索引范围，并拒绝同名歧义。
    let paths = project
        .find_files(&format!("{dir}uni_modules/*/components/{tag}/{tag}.vue"), 2)
        .ok()?;
    let [only] = paths.as_slice() else {
        return None;
    };
    let root = project.root().ok()?.replace('\\', "/");
    only.replace('\\', "/")
        .strip_prefix(root.trim_end_matches('/'))?
        .strip_prefix('/')
        .map(str::to_owned)
}

/// 从入口文件的静态注册与导入绑定找组件，注册名与文件名可以完全不同。
fn global_component(project: &Project, dir: &str, names: &[&str]) -> Option<String> {
    let mut found = None;
    for entry in ["main.js", "main.ts"] {
        let path = format!("{dir}{entry}");
        if !project.exists(&path).unwrap_or(false) {
            continue;
        }
        let text = project.read_file(&path).ok()?;
        if !text.contains("component") {
            continue;
        }
        let arena = Allocator::default();
        let program = Parser::new(&arena, &text, SourceType::from_path(&path).ok()?)
            .parse()
            .program;
        let semantic = SemanticBuilder::new().build(&program).semantic;
        let mut vue = HashSet::new();
        let mut factories = HashSet::new();
        let mut defaults = HashMap::new();
        for stmt in &program.body {
            let Statement::ImportDeclaration(i) = stmt else {
                continue;
            };
            if i.import_kind.is_type() {
                continue;
            }
            for spec in i.specifiers.iter().flatten() {
                match spec {
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                        let Some(id) = s.local.symbol_id.get() else {
                            continue;
                        };
                        if i.source.value == "vue" {
                            vue.insert(id);
                        } else {
                            defaults.insert(id, i.source.value.as_str());
                        }
                    }
                    ImportDeclarationSpecifier::ImportSpecifier(s)
                        if i.source.value == "vue"
                            && !s.import_kind.is_type()
                            && matches!(
                                s.imported.name().as_str(),
                                "createApp" | "createSSRApp"
                            ) =>
                    {
                        if let Some(id) = s.local.symbol_id.get() {
                            factories.insert(id);
                        }
                    }
                    _ => {}
                }
            }
        }
        let binding = |e: &Expression<'_>| {
            let Expression::Identifier(id) = e.get_inner_expression() else {
                return None;
            };
            semantic
                .scoping()
                .get_reference(id.reference_id.get()?)
                .symbol_id()
        };
        // Vue 3 的 app 常在 createApp 函数内部创建，按词法绑定区分同名的局部变量。
        let mut receivers = vue;
        for node in semantic.nodes().iter() {
            let AstKind::VariableDeclarator(v) = node.kind() else {
                continue;
            };
            let Some(Expression::CallExpression(create)) =
                v.init.as_ref().map(|e| e.get_inner_expression())
            else {
                continue;
            };
            if binding(&create.callee).is_some_and(|id| factories.contains(&id))
                && let Some(id) =
                    v.id.get_binding_identifier()
                        .and_then(|id| id.symbol_id.get())
            {
                receivers.insert(id);
            }
        }
        for node in semantic.nodes().iter() {
            let AstKind::CallExpression(c) = node.kind() else {
                continue;
            };
            let Expression::StaticMemberExpression(m) = c.callee.get_inner_expression() else {
                continue;
            };
            if m.property.name != "component"
                || c.arguments.len() != 2
                || !binding(&m.object).is_some_and(|id| receivers.contains(&id))
            {
                continue;
            }
            let Some(Expression::StringLiteral(name)) = c.arguments[0].as_expression() else {
                continue;
            };
            if !names.contains(&name.value.as_str()) {
                continue;
            }
            let id = binding(c.arguments[1].as_expression()?)?;
            let target = local_file(project, &path, dir, defaults.get(&id)?)?;
            // 条件编译可能给同名组件选择不同实现，此时不猜测使用哪一个。
            if found.as_ref().is_some_and(|known| known != &target) {
                return None;
            }
            found = Some(target);
        }
    }
    found
}
