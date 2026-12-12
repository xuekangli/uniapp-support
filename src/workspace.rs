//! 将工作区中的工程根目录、源码目录和 IDE 运行配置对应起来。
use crate::Layout;
use openidea_plugin::{Error, Invocation, PickItem, Project, host};
use std::collections::BTreeSet;

/// 插件运行在 WASM 中，不能用宿主操作系统的 Path 规则解释 Windows 盘符。
/// 先校验绝对路径的目录边界，再生成仅供 project.read 使用的相对路径。
fn relative_dir(root: &str, cwd: &str) -> Result<String, Error> {
    let root = root.trim_end_matches('/');
    let path = cwd.replace('\\', "/");
    let outside = || Error::Invalid(format!("工作目录 {cwd} 必须位于当前工作区 {root} 内。"));
    let relative = if path.starts_with('/') || path.as_bytes().get(1) == Some(&b':') {
        let prefix = path.get(..root.len()).ok_or_else(outside)?;
        let windows = root.as_bytes().get(1) == Some(&b':') || root.starts_with("//");
        if prefix != root && !(windows && prefix.eq_ignore_ascii_case(root)) {
            return Err(outside());
        }
        let rest = &path[root.len()..];
        if !rest.is_empty() && !rest.starts_with('/') {
            return Err(outside());
        }
        rest
    } else {
        path.as_str()
    };
    let mut dir = String::new();
    for part in relative.split('/') {
        match part {
            "" | "." => continue,
            "$PROJECT_DIR$" | "$ContentRoot$" if dir.is_empty() => continue,
            ".." => return Err(outside()),
            _ if part.contains([':', '\0']) => return Err(outside()),
            _ => {
                dir.push_str(part);
                dir.push('/');
            }
        }
    }
    Ok(dir)
}

/// 两种布局都需要同一目录内的两份清单，避免跨项目拼接配置。
fn has_manifests(project: &Project, dir: &str) -> bool {
    project.exists(&format!("{dir}pages.json")).unwrap_or(false)
        && project
            .exists(&format!("{dir}manifest.json"))
            .unwrap_or(false)
}

/// 运行时沿用根布局的 App 入口检查；返回 true 表示工程使用 src 布局。
pub(super) fn source_layout(project: &Project, dir: &str) -> Option<bool> {
    if has_manifests(project, &format!("{dir}src/")) {
        return Some(true);
    }
    (has_manifests(project, dir)
        && ["App.vue", "App.nvue"]
            .iter()
            .any(|file| project.exists(&format!("{dir}{file}")).unwrap_or(false)))
    .then_some(false)
}

/// src 布局的脚本和依赖位于上一级。仅剥离完整目录名，保留 mysrc 等项目名。
fn project_dir(src: &str) -> &str {
    src.strip_suffix("src/")
        .filter(|s| s.is_empty() || s.ends_with('/'))
        .unwrap_or(src)
}

/// 按文件的父目录逐级向上找最近的源码目录。编辑时允许 App.vue 尚未创建。
pub(super) fn source_dir(project: &Project, relative: &str) -> Option<String> {
    let mut dir = relative;
    loop {
        dir = dir.rfind('/').map_or("", |i| &dir[..=i]);
        if has_manifests(project, dir) {
            return Some(dir.to_owned());
        }
        // CLI 根目录中的 JS/TS 文件也可能引用 src 下的 @/ 模块。
        let src = format!("{dir}src/");
        if has_manifests(project, &src) {
            return Some(src);
        }
        dir = dir.strip_suffix('/')?;
    }
}

impl Layout {
    /// 有指定子目录时直接读取该工程，即使配置错误也不改跑其他项目。
    /// 工具菜单优先跟随编辑器；没有明确目标时才查询工作区索引。
    pub(super) fn resolve(
        project: &Project,
        ctx: &Invocation,
        cwd: Option<&str>,
    ) -> Result<Self, Error> {
        let root = project.root()?.replace('\\', "/");
        let root = root.trim_end_matches('/');
        if let Some(cwd) = cwd {
            let dir = relative_dir(root, cwd)?;
            if !dir.is_empty() {
                return Self::detect(project, &dir);
            }
        } else if let Some(editor) = ctx.editor() {
            let path = editor.path().replace('\\', "/");
            if let Some(relative) = path.strip_prefix(root).and_then(|s| s.strip_prefix('/'))
                && let Some(src) = source_dir(project, relative)
            {
                return Self::detect(project, project_dir(&src));
            }
        }
        if source_layout(project, "").is_some() {
            return Self::detect(project, "");
        }

        // 仅收集候选目录，选定后再读 package.json。某个工程的坏脚本不影响其他工程。
        let mut dirs = BTreeSet::new();
        let files = project.find_files("**/pages.json", 1000)?;
        // 结果被截断时不能假设唯一匹配，要求明确指定目录以免启动别的工程。
        if files.len() == 1000 {
            return Err("工作区内的页面清单过多，请在运行配置中直接指定子工程工作目录。".into());
        }
        for file in files {
            let file = file.replace('\\', "/");
            let Some(dir) = file
                .strip_prefix(root)
                .and_then(|s| s.strip_prefix('/'))
                .and_then(|s| s.strip_suffix("pages.json"))
            else {
                continue;
            };
            if dir.split('/').any(|s| {
                matches!(
                    s,
                    "node_modules"
                        | "dist"
                        | "unpackage"
                        | "uni_modules"
                        | ".git"
                        | ".openidea"
                        | ".."
                )
            }) {
                continue;
            }
            let dir = project_dir(dir);
            if !dir.is_empty() && source_layout(project, dir).is_some() {
                dirs.insert(dir.trim_end_matches('/').to_owned());
            }
        }
        let dirs: Vec<_> = dirs.into_iter().collect();
        let selected = match dirs.as_slice() {
            [] => {
                return Err("未找到 uni-app 工程。请将运行配置的工作目录设为包含 pages.json 或 src/pages.json 的子工程根目录。".into());
            }
            [only] => only,
            _ => {
                let items: Vec<_> = dirs
                    .iter()
                    .enumerate()
                    .map(|(i, dir)| PickItem::new(&i.to_string(), dir))
                    .collect();
                let key = host::pick("选择 uni-app 工程", &items)?.ok_or(Error::Cancelled)?;
                key.parse::<usize>()
                    .ok()
                    .and_then(|i| dirs.get(i))
                    .ok_or(Error::Cancelled)?
            }
        };
        Self::detect(project, &format!("{selected}/"))
    }
}
