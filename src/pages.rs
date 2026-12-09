//! 将 pages.json 的页面声明映射为 IDE 原生文档链接。
use crate::UniApp;
use jsonc_parser::{ast::Object, parse_to_ast};
use openidea_plugin::{
    Position, Range, host,
    language_features::{Document, DocumentLink, LanguageFeatures},
};

/// 只接受工程内相对路径，避免把清单中的任意 URI、绝对路径或上级路径暴露为链接。
fn safe_path(path: &str) -> bool {
    !path.contains([':', '\\', '\0']) && path.split('/').all(|s| !matches!(s, "" | "." | ".."))
}

/// 解析 JSONC 语法树以保留原文位置。OpenIDEA 使用 UTF-16 列，解析器提供 UTF-8 byte offset。
fn links(text: &str, dir: &str, exists: impl Fn(&str) -> bool) -> Vec<DocumentLink> {
    let Ok(tree) = parse_to_ast(text, &Default::default(), &Default::default()) else {
        return vec![];
    };
    let Some(obj) = tree.value.as_ref().and_then(|v| v.as_object()) else {
        return vec![];
    };
    let mut line_starts = vec![0];
    line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let position = |byte| {
        let line = line_starts.partition_point(|s| *s <= byte) - 1;
        Position::new(
            line as u32,
            text[line_starts[line]..byte].encode_utf16().count() as u32,
        )
    };
    let mut result = Vec::new();
    let mut pages = |group: &Object, sub: &str| {
        let Some(list) = group.get_array("pages") else {
            return;
        };
        for item in &list.elements {
            let Some(path) = item.as_object().and_then(|o| o.get_string("path")) else {
                continue;
            };
            if !safe_path(&path.value) {
                continue;
            }
            let base = format!("{dir}{sub}{}", path.value);
            if let Some(target) = ["vue", "nvue"]
                .iter()
                .map(|ext| format!("{base}.{ext}"))
                .find(|p| exists(p))
            {
                result.push(DocumentLink {
                    range: Range::new(position(path.range.start + 1), position(path.range.end - 1)),
                    target,
                });
            }
        }
    };
    pages(obj, "");
    for key in ["subPackages", "subpackages"] {
        if let Some(groups) = obj.get_array(key) {
            for group in groups.elements.iter().filter_map(|v| v.as_object()) {
                if let Some(root) = group.get_string("root") {
                    let root = root.value.trim_end_matches('/');
                    if safe_path(root) {
                        pages(group, &format!("{root}/"))
                    }
                }
            }
        }
    }
    result
}

impl LanguageFeatures for UniApp {
    /// 仅响应当前项目根或 src 下的 uni-app 页面清单。兼容 Windows 分隔符。
    fn document_links(&mut self, doc: &Document) -> Vec<DocumentLink> {
        let path = doc.path.replace('\\', "/");
        if !path.ends_with("/pages.json") {
            return vec![];
        }
        let Some(project) = host::project_of(&doc.path) else {
            return vec![];
        };
        let Ok(root) = project.root() else {
            return vec![];
        };
        let root = root.replace('\\', "/");
        let Some(relative) = path
            .strip_prefix(root.trim_end_matches('/'))
            .and_then(|s| s.strip_prefix('/'))
        else {
            return vec![];
        };
        let dir = match relative {
            "pages.json" => "",
            "src/pages.json" => "src/",
            _ => return vec![],
        };
        if !project
            .exists(&format!("{dir}manifest.json"))
            .unwrap_or(false)
        {
            return vec![];
        }
        links(&doc.text, dir, |p| project.exists(p).unwrap_or(false))
    }
}
