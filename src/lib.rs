//! uni-app 工程检测、运行前检查和 OpenIDEA 扩展入口。
mod api_hover;
mod components;
mod devtools;
mod events;
mod pages;
mod setup;
mod styles;
mod symbols;
mod workspace;
use openidea_plugin::{
    Context, Error, Event, Invocation, NotificationLevel, PickItem, Plugin, PluginRunConfiguration,
    Project, RunConfigurations, host, register_plugin,
};
use serde_json::{Value, json};

const TARGETS: [(&str, &str); 8] = [
    ("uni-web", "运行 H5"),
    ("uni-weixin", "运行微信小程序"),
    ("uni-alipay", "运行支付宝小程序"),
    ("uni-android", "运行 Android"),
    ("uni-build-web", "构建 Web 静态文件"),
    ("uni-build-weixin", "构建微信小程序代码"),
    ("uni-build-alipay", "构建支付宝小程序代码"),
    ("uni-build-android", "构建 Android 本地资源"),
];

/// 同时启动微信和支付宝监听；需用户在运行配置中显式选择，执行项目的 dev:all。
const BOTH_TARGET: (&str, &str) = ("uni-both", "同时运行微信 + 支付宝");

/// 需要自动打开或手动打开的小程序开发者工具。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// 微信开发者工具。
    Weixin,
    /// 支付宝小程序开发者工具。
    Alipay,
}

#[derive(Default)]
pub struct UniApp {
    // 宿主在授权变更后重建插件实例；保留本次激活时的实际授权。
    grants: Vec<String>,
    // 宿主重载会丢弃动态脚本入口。只为本次实例成功枚举过的项目使用对应包管理器。
    script_managers: std::collections::HashMap<String, String>,
    // 等待编译结果的运行与工作区绑定，避免并行运行打开另一个项目的产物。
    devtools: Vec<devtools::Pending>,
}

/// 保留脚本和包管理器，以便生成配置与实际点击运行时使用同一种识别规则。
struct Layout {
    // dir 是相对工作区的工程前缀（非空时以 / 结尾），root 是交给外部工具的绝对路径。
    dir: String,
    root: String,
    in_src: bool,
    cli: bool,
    manager: String,
    scripts: Value,
}

const HX_NODE: &str = "hbuilderx-node";

/// 自动配置使用短 ID。宿主为用户新建的配置也可能分配 plugin: 前缀，事件中必须保留其完整 ID。
fn detector_id(snap: &Value) -> Option<&str> {
    if snap["kind"] == "plugin:lixuekang.uniapp:target" {
        return None;
    }
    let id = snap["id"].as_str()?;
    // 多根工作区的检测 ID 还可能带有 workspace:<索引>: 前缀。
    let raw = id
        .strip_prefix("workspace:")
        .and_then(|s| s.split_once(':'))
        .map_or(id, |(_, id)| id);
    raw.strip_prefix("plugin:lixuekang.uniapp:")
}

/// 将版本和项目目录作为独立参数传入固定启动脚本，兼容带 BOM、注释的 manifest。
fn compiler_args(project: &Project, layout: &Layout, target: &str) -> Result<Vec<String>, Error> {
    let src = if layout.in_src { "src/" } else { "" };
    let manifest = format!("{}{src}manifest.json", layout.dir);
    let source = project.read_file(&manifest)?;
    let Some(jsonc_parser::JsonValue::Object(config)) =
        jsonc_parser::parse_to_value(source.trim_start_matches('\u{feff}'), &Default::default())
            .map_err(|e| format!("{manifest} 解析失败：{e}"))?
    else {
        return Err(format!("{manifest} 必须包含工程配置对象。").into());
    };
    let version = match config.get("vueVersion") {
        None => "2",
        Some(jsonc_parser::JsonValue::String(s)) => s.as_ref(),
        Some(jsonc_parser::JsonValue::Number(n)) => n,
        _ => return Err("manifest.json 中的 vueVersion 应为 2 或 3。".into()),
    };
    if !matches!(version, "2" | "3") {
        return Err(format!("独立编译暂不支持 vueVersion={version}。").into());
    }
    Ok(vec![
        "-e".into(),
        include_str!("standalone-h5.cjs").into(),
        "--".into(),
        version.into(),
        layout.root.clone(),
        target.into(),
        if layout.in_src { "src" } else { "root" }.into(),
    ])
}

/// 判断路径是否为绝对路径，兼容 Unix 与 Windows 盘符。
fn absolute_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.starts_with('/')
        || value.starts_with("//")
        || (bytes.len() > 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

/// 按简单 shell 规则拆分脚本参数，只读取字面量，支持引号和引号内空格。
fn script_tokens(text: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in text.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Some(tokens)
}

/// 目标对应的 uni-app 平台目录名。
fn platform_for(id: &str) -> Option<&'static str> {
    match id {
        "uni-web" | "uni-build-web" => Some("h5"),
        "uni-weixin" | "uni-build-weixin" => Some("mp-weixin"),
        "uni-alipay" | "uni-build-alipay" => Some("mp-alipay"),
        "uni-android" | "uni-build-android" => Some("app-plus"),
        _ => None,
    }
}

/// 将相对路径规范化为不带 `./`、限制在工程内的目录。
fn normalize_relative_output(value: &str) -> Option<String> {
    let value = value.replace('\\', "/");
    let mut parts = Vec::new();
    for part in value.split('/') {
        match part {
            "" | "." => continue,
            ".." => return None,
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl Layout {
    /// HBuilderX 项目常有 npm 依赖，只有源码布局或 uni 脚本才能把它识别为 CLI 工程。
    fn detect(project: &Project, dir: &str) -> Result<Self, Error> {
        let exists = |path: &str| project.exists(&format!("{dir}{path}")).unwrap_or(false);
        let in_src = workspace::source_layout(project, dir).ok_or_else(|| {
            format!("工作目录 {dir} 不是 uni-app 工程，请选择包含 pages.json 或 src/pages.json 的工程根目录。")
        })?;
        let mut root = project.root()?.replace('\\', "/");
        if !dir.is_empty() {
            root = format!(
                "{}/{}",
                root.trim_end_matches('/'),
                dir.trim_end_matches('/')
            );
        }
        let pkg: Value = if exists("package.json") {
            serde_json::from_str(
                project
                    .read_file(&format!("{dir}package.json"))?
                    .trim_start_matches('\u{feff}'),
            )
            .map_err(|e| format!("{dir}package.json 格式错误：{e}"))?
        } else {
            Value::Null
        };
        let scripts = pkg["scripts"].clone();
        // 只有明确的平台脚本才把根布局识别为 CLI 工程；dev:all 需用户显式配置双端目标。
        let uni_script = scripts.as_object().is_some_and(|scripts| {
            scripts.keys().any(|k| {
                matches!(
                    k.as_str(),
                    "dev:h5"
                        | "build:h5"
                        | "dev:mp-weixin"
                        | "build:mp-weixin"
                        | "dev:mp-alipay"
                        | "build:mp-alipay"
                        | "build:app-plus"
                        | "build:app"
                )
            })
        });
        let pm = pkg["packageManager"]
            .as_str()
            .and_then(|s| s.split('@').next())
            .filter(|s| !s.is_empty());
        let preference = host::setting_string("packageManager");
        let manager = preference
            .as_deref()
            .filter(|v| matches!(*v, "npm" | "pnpm" | "yarn"))
            .or(pm)
            .unwrap_or_else(|| {
                if exists("pnpm-lock.yaml") {
                    "pnpm"
                } else if exists("yarn.lock") {
                    "yarn"
                } else {
                    "npm"
                }
            })
            .to_owned();
        Ok(Self {
            dir: dir.to_owned(),
            root,
            in_src,
            cli: in_src || uni_script,
            manager,
            scripts,
        })
    }

    /// 项目脚本名称均由固定表列出，不直接执行用户输入。
    fn cli_script(&self, id: &str) -> Option<&'static str> {
        match id {
            "uni-web" => Some("dev:h5"),
            "uni-weixin" => Some("dev:mp-weixin"),
            "uni-alipay" => Some("dev:mp-alipay"),
            "uni-both" => Some("dev:all"),
            "uni-build-web" => Some("build:h5"),
            "uni-build-weixin" => Some("build:mp-weixin"),
            "uni-build-alipay" => Some("build:mp-alipay"),
            "uni-build-android" if self.scripts["build:app"].is_string() => Some("build:app"),
            "uni-build-android" => Some("build:app-plus"),
            _ => None,
        }
    }

    /// 项目是否实际提供了目标对应的脚本。
    fn script_exists(&self, id: &str) -> bool {
        self.cli_script(id)
            .is_some_and(|script| self.scripts[script].is_string())
    }

    /// 执行项目脚本目标，校验包管理器和脚本声明。
    fn script_command(&self, id: &str) -> Result<(String, Vec<String>), Error> {
        let script = self.cli_script(id).ok_or("未知 uni-app 运行目标。")?;
        if !matches!(self.manager.as_str(), "npm" | "pnpm" | "yarn") {
            return Err(format!(
                "不支持 packageManager={}，请选择 npm、pnpm 或 Yarn。",
                self.manager
            )
            .into());
        }
        if !self.scripts[script].is_string() {
            let missing = if id == "uni-build-android" {
                "build:app 或 build:app-plus"
            } else {
                script
            };
            return Err(format!("package.json 缺少 scripts 中的 {missing}。").into());
        }
        Ok((self.manager.clone(), vec!["run".into(), script.into()]))
    }

    /// 生成实际运行的参数数组。根布局工程保留内置编译方式，仅在对应脚本存在时使用项目脚本。
    fn command(&self, id: &str, project: &Project) -> Result<(String, Vec<String>), Error> {
        if id == "uni-both" {
            return self.script_command(id);
        }
        if !TARGETS.iter().any(|(target, _)| *target == id) {
            return Err("未知 uni-app 运行目标。".into());
        }
        if id == "uni-android" || !self.cli {
            return Ok((HX_NODE.into(), compiler_args(project, self, id)?));
        }
        if self.in_src || self.script_exists(id) {
            return self.script_command(id);
        }
        Ok((HX_NODE.into(), compiler_args(project, self, id)?))
    }

    /// HBuilderX 内置编译器的固定产物目录。
    fn builtin_output(id: &str) -> Result<String, String> {
        let platform = platform_for(id).ok_or("当前目标不支持内置产物路径。")?;
        let mode = if id.starts_with("uni-build-") {
            "build"
        } else {
            "dev"
        };
        Ok(format!("unpackage/dist/{mode}/{platform}"))
    }

    /// 把脚本中的 UNI_OUTPUT_DIR 规范化为相对工程根目录的路径，并拒绝工程外路径。
    fn resolve_output_value(&self, value: &str) -> Result<String, String> {
        let value = value.replace('\\', "/");
        if absolute_path(&value) {
            let root = self.root.replace('\\', "/");
            let root = root.trim_end_matches('/');
            let windows = root.as_bytes().get(1) == Some(&b':');
            let (root_cmp, value_cmp) = if windows {
                (root.to_ascii_lowercase(), value.to_ascii_lowercase())
            } else {
                (root.to_owned(), value.clone())
            };
            let prefix = format!("{root_cmp}/");
            if value_cmp == root_cmp {
                return Err("UNI_OUTPUT_DIR 不能指向工程根目录本身".into());
            }
            if !value_cmp.starts_with(&prefix) {
                return Err(format!(
                    "UNI_OUTPUT_DIR={value} 不在当前工程 {root} 内，无法自动定位产物目录"
                ));
            }
            let rest = &value[prefix.len()..];
            return normalize_relative_output(rest)
                .ok_or_else(|| format!("UNI_OUTPUT_DIR={value} 不是工程内的有效目录"));
        }
        normalize_relative_output(&value)
            .ok_or_else(|| format!("UNI_OUTPUT_DIR={value} 不是工程内的有效相对目录"))
    }

    /// 从项目脚本里的 UNI_OUTPUT_DIR 读取自定义产物目录；未设置时使用 CLI 默认值。
    fn script_output(&self, id: &str) -> Result<String, String> {
        let script = self.cli_script(id).ok_or("当前目标不支持项目脚本。")?;
        let text = self.scripts[script].as_str().unwrap_or_default();
        let tokens = script_tokens(text).ok_or_else(|| {
            format!("无法解析 scripts 中 {script} 的引号，请使用字面量 UNI_OUTPUT_DIR 路径")
        })?;
        let value = tokens
            .iter()
            .find_map(|token| token.strip_prefix("UNI_OUTPUT_DIR="));
        if let Some(value) = value {
            if value.is_empty()
                || value.contains('$')
                || value.contains('`')
                || (value.matches('%').count() > 1)
            {
                return Err(format!(
                    "无法解析 scripts 中 {script} 的 UNI_OUTPUT_DIR={value}，请使用字面量路径"
                ));
            }
            return self.resolve_output_value(value);
        }
        let mode = if id.starts_with("uni-build-") {
            "build"
        } else {
            "dev"
        };
        let platform = match id {
            "uni-build-android" if self.scripts["build:app"].is_string() => "app",
            _ => platform_for(id).ok_or("当前目标没有默认产物目录。")?,
        };
        Ok(format!("dist/{mode}/{platform}"))
    }

    /// 按本次实际选择的编译器返回产物目录：内置编译器和项目脚本分开处理。
    fn output_for(&self, id: &str, builtin: bool) -> Result<String, String> {
        if builtin {
            return Self::builtin_output(id);
        }
        if id == "uni-both" {
            return Err("双端目标没有单一产物目录。".into());
        }
        self.script_output(id)
    }
}

impl RunConfigurations for UniApp {
    /// 配置枚举只读项目文件；只为实际存在的项目脚本生成配置，双端目标需手动选择。
    fn configurations(&mut self, root: &str) -> Vec<PluginRunConfiguration> {
        self.script_managers.remove(&root.replace('\\', "/"));
        let Some(project) = host::project_of(root) else {
            return vec![];
        };
        let Ok(layout) = Layout::detect(&project, "") else {
            return vec![];
        };
        // 固定使用内置 Node 的入口全部在清单里注册，权限重载后不依赖动态缓存。
        if !layout.cli {
            return vec![];
        }
        self.script_managers
            .insert(layout.root.clone(), layout.manager.clone());
        TARGETS
            .iter()
            .filter(|(id, _)| *id != "uni-android")
            .filter_map(|&(id, title)| {
                // 只为项目实际提供的脚本生成配置，避免误报或展示无法运行的入口。
                if !layout.script_exists(id) {
                    return None;
                }
                let (program, args) = layout.script_command(id).ok()?;
                Some(PluginRunConfiguration {
                    id: format!("{id}-script"),
                    name: format!("Uniapp Support · {title}（项目脚本）"),
                    program,
                    args,
                    ..Default::default()
                })
            })
            .collect()
    }
}

/// 通过已授权的内置 Node 调用配套 ADB。ADB 不可用时仍保留资源监听。
fn android_device(raw: &str) -> Result<Option<(String, bool)>, Error> {
    let data: Value = serde_json::from_str(raw.trim())
        .map_err(|_| Error::Invalid("无法解析 Android 设备列表。".into()))?;
    let devices = data["devices"]
        .as_array()
        .ok_or("ADB 返回了无效设备列表。")?;
    let items: Vec<_> = devices
        .iter()
        .filter_map(|d| {
            let key = d["udid"].as_str().filter(|s| !s.is_empty())?;
            Some(PickItem::new(key, d["name"].as_str().unwrap_or(key)).description(key))
        })
        .collect();
    let preferred = host::setting_string("androidDevice").unwrap_or_default();
    let serial = if !preferred.trim().is_empty() {
        items
            .iter()
            .find(|device| device.key == preferred.trim())
            .ok_or_else(|| {
                format!(
                    "首选 Android 设备 {preferred} 未连接。请连接设备或清空高级设置中的序列号。"
                )
            })?
            .key
            .clone()
    } else {
        match items.as_slice() {
            [] => {
                let reason = data["error"]
                    .as_str()
                    .unwrap_or("未连接可用设备，请检查 USB 调试及设备授权。");
                host::notify(
                    NotificationLevel::Info,
                    "Android 仅监听编译",
                    &format!("{reason} 连接后重新运行即可同步到真机。"),
                );
                return Ok(None);
            }
            [only] => only.key.clone(),
            _ => host::pick("选择 Android 设备", &items)?.ok_or(Error::Cancelled)?,
        }
    };
    let install = devices
        .iter()
        .any(|d| d["udid"] == serial && d["installed"] == false);
    if install
        && (data["base"] != true
            || !host::confirm(
                "安装 Android 标准运行基座",
                &format!(
                    "设备 {serial} 尚未安装标准基座。是否安装 HBuilderX 自带的 android_base.apk？跳过后仅监听编译。"
                ),
            )?)
    {
        host::notify(
            NotificationLevel::Info,
            "Android 仅监听编译",
            "没有安装标准基座，产物保存在 unpackage/dist/dev/app-plus。",
        );
        return Ok(None);
    }
    Ok(Some((serial, install)))
}

impl Plugin for UniApp {
    /// 记录 OpenIDEA 已核准的能力，无需运行外部程序探测权限。
    fn activate(&mut self, ctx: &Context) -> Result<(), Error> {
        self.grants.clone_from(&ctx.capabilities);
        Ok(())
    }

    /// 根据本次运行的编译结果打开对应开发者工具，停止或重启时清理待处理记录。
    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let project = ctx.project().or_else(host::invoking_project);
        let root = project.as_ref().and_then(|p| p.root().ok());
        for event in events {
            if let Event::Timer(timer) = event {
                devtools::expire(&mut self.devtools, timer, root.as_deref());
            } else if let (Some(project), Some(root)) = (&project, &root) {
                devtools::handle(&mut self.devtools, event, project, root);
            }
        }
        if self.devtools.is_empty() {
            devtools::unsubscribe();
        }
    }

    /// 原生运行菜单与自定义配置共用此启动前检查。取消选择不会启动进程。
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        if id == "setup" {
            host::open_settings(Some("runtime"))?;
            return Ok(None);
        }
        if matches!(
            id,
            "runtime-report" | "runtime-bind" | "wechat-report" | "alipay-report"
        ) {
            return self.runtime_page_action(id, ctx);
        }
        if matches!(id, "tools" | "check-tools") {
            // 保留早期版本的命令入口；原生设置页的检查独立执行。
            host::reveal_view("environment")?;
            return Ok(None);
        }
        if id == "edit-configs" {
            host::open_edit_configurations(None)?;
            return Ok(None);
        }
        if id == "permissions" {
            host::open_permissions()?;
            return Ok(None);
        }
        let snap: Value = arg
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null);
        let project = ctx
            .project()
            .or_else(host::invoking_project)
            .ok_or("请先打开 uni-app 工程。")?;
        // 保存的配置始终以自己的工作目录为准，切换编辑器不会改变它启动的工程。
        let layout = match id {
            "prepare" => Layout::resolve(&project, ctx, Some(snap["cwd"].as_str().unwrap_or("")))?,
            "wechat" | "create-wechat" | "alipay" | "create-alipay" => {
                Layout::resolve(&project, ctx, None)?
            }
            "run-h5" => Layout::detect(&project, "")?,
            _ => return Err(Error::NotFound(id.into())),
        };
        let root = &layout.root;
        let dir = &layout.dir;
        if id == "run-h5" {
            // 清单注册的入口在进程授权后立即可用，沿用原生 Run 窗口和停止按钮。
            self.require_tool(HX_NODE, "运行 H5")?;
            host::start_run(
                "uni-web",
                &compiler_args(&project, &layout, "uni-web")?,
                false,
            )?;
            return Ok(None);
        }
        if id == "create-wechat" || id == "create-alipay" {
            // 只响应用户主动新建。由宿主分配新 ID，保留已经调整过的配置及环境变量。
            let name = root.rsplit('/').next().unwrap_or(root);
            let (label, target) = if id == "create-wechat" {
                ("运行微信小程序", "uni-weixin")
            } else {
                ("运行支付宝小程序", "uni-alipay")
            };
            let saved = host::upsert_run_configuration(&openidea_plugin::RunConfigDraft {
                type_id: "target".into(),
                name: format!("{name} · {label}"),
                cwd: Some(root.clone()),
                params: vec![("uniTarget".into(), target.into())],
                ..Default::default()
            })?;
            host::open_edit_configurations(Some(&saved))?;
            return Ok(None);
        }
        if id == "wechat" || id == "alipay" {
            // 工具菜单同时支持内置产物和项目脚本产物，路径必须来自同一次解析规则。
            let wechat = id == "wechat";
            let tool = if wechat { Tool::Weixin } else { Tool::Alipay };
            let target = if wechat { "uni-weixin" } else { "uni-alipay" };
            let builtin_default = if wechat {
                "unpackage/dist/dev/mp-weixin"
            } else {
                "unpackage/dist/dev/mp-alipay"
            };
            let script_default = if wechat {
                "dist/dev/mp-weixin"
            } else {
                "dist/dev/mp-alipay"
            };
            let mut candidates = vec![builtin_default.to_owned()];
            let mut parse_issue = None;
            if layout.cli || layout.script_exists(target) {
                match layout.script_output(target) {
                    Ok(path) => candidates.push(path),
                    Err(err) => parse_issue = Some(err),
                }
                candidates.push(script_default.to_owned());
            }
            let mut outputs = Vec::new();
            for path in candidates {
                if !path.is_empty()
                    && !outputs.iter().any(|item: &PickItem| item.key == path)
                    && project.exists(&format!("{dir}{path}/app.json"))?
                {
                    outputs.push(PickItem::new(&path, &path));
                }
            }
            let found = if parse_issue.is_some() && !outputs.is_empty() {
                // 无法可靠解析脚本目录时让用户确认已有候选，不静默打开可能过期的默认目录。
                host::pick(
                    if wechat {
                        "无法解析脚本产物目录，请确认微信开发产物"
                    } else {
                        "无法解析脚本产物目录，请确认支付宝开发产物"
                    },
                    &outputs,
                )?
                .ok_or(Error::Cancelled)?
            } else {
                match outputs.as_slice() {
                    [] => {
                        if let Some(err) = parse_issue {
                            return Err(
                                format!("{err}。请在运行日志确认产物目录后手动导入。").into()
                            );
                        }
                        let expected = if layout.cli || layout.script_exists(target) {
                            layout
                                .script_output(target)
                                .unwrap_or_else(|_| script_default.to_owned())
                        } else {
                            builtin_default.to_owned()
                        };
                        return Err(format!(
                            "请先运行{}，等待生成 {dir}{expected}/app.json，或在运行日志确认产物目录后手动导入。",
                            if wechat { "微信小程序" } else { "支付宝小程序" }
                        )
                        .into());
                    }
                    [only] => only.key.clone(),
                    _ => host::pick(
                        if wechat {
                            "选择微信开发产物"
                        } else {
                            "选择支付宝开发产物"
                        },
                        &outputs,
                    )?
                    .ok_or(Error::Cancelled)?,
                }
            };
            self.require_tool(
                if wechat { "wechat-cli" } else { "alipay-cli" },
                if wechat {
                    "打开微信开发者工具"
                } else {
                    "打开支付宝开发者工具"
                },
            )?;
            devtools::open(tool, &format!("{root}/{found}"))?;
            return Ok(None);
        }
        let detected = detector_id(&snap);
        let target = snap["params"]["uniTarget"]
            .as_str()
            .or(detected)
            .unwrap_or("uni-web");
        let target = target.strip_suffix("-script").unwrap_or(target);
        // 仅自动检测项由宿主按照 ID 固定可执行文件。用户配置按自己的目标和工作目录重新识别。
        let automatic = detected.filter(|_| snap["detected"] == true);
        let script = automatic.is_some_and(|id| id.ends_with("-script"));
        let auto_builtin = automatic.is_some() && !script;
        let previous = snap["command"].as_str().unwrap_or_default();
        // 旧版 CLI 的微信和构建项与新版内置入口同名。保留原有选择意图，提示重新选择。
        if (auto_builtin
            && (matches!(previous, "npm" | "pnpm" | "yarn")
                || (layout.in_src && target != "uni-android")))
            || (script
                && (!layout.cli
                    || target == "uni-android"
                    || self.script_managers.get(root) != Some(&layout.manager)
                    || (!previous.is_empty() && previous != layout.manager)))
        {
            let message = "项目脚本运行配置已过期。请重新打开工程，在顶部重新选择带“项目脚本”的目标，或在“编辑运行配置”中新建 Uniapp Support 配置。";
            let _ = host::notify_with_actions(
                NotificationLevel::Warning,
                "请更新运行配置",
                message,
                &[openidea_plugin::NotificationAction::new(
                    "编辑运行配置",
                    "edit-configs",
                )],
            );
            return Err(Error::Invalid(message.into()));
        }
        let (program, mut args) = if auto_builtin {
            if !TARGETS.iter().any(|(id, _)| *id == target) {
                return Err("未知 uni-app 运行目标。".into());
            }
            (HX_NODE.into(), compiler_args(&project, &layout, target)?)
        } else {
            layout.command(target, &project)?
        };
        // 以本次实际选择的编译器为准；保存配置和自动检测都必须一致。
        let builtin = program == HX_NODE;
        let title = TARGETS
            .iter()
            .chain([&BOTH_TARGET])
            .find(|(id, _)| *id == target)
            .map(|(_, title)| *title)
            .unwrap_or(target);
        self.require_tool(&program, title)?;
        if program == HX_NODE {
            // 短检查能在 Run 中报告绑错 Node 或缺少编译器；开发服务交给宿主管理。
            setup::check_compiler(&project, &args)
                .map_err(|error| setup::permission_tip(error.to_string()))?;
            if target == "uni-android" {
                let scan = project.run_process(
                    HX_NODE,
                    &["-e".into(), include_str!("android-devices.cjs").into()],
                    None,
                )?;
                if scan.status != Some(0) {
                    return Err(format!("Android 设备检查失败：{}", scan.stderr.trim()).into());
                }
                if let Some((serial, install)) = android_device(&scan.stdout)? {
                    // 设备参数独立传递，脚本始终来自签名包，绝不拼接项目输入。
                    args[1].push_str(include_str!("android-sync.cjs"));
                    args.push(serial);
                    if install {
                        args.push("install".into());
                    }
                }
            }
        } else if !project.exists(&format!("{dir}node_modules"))?
            && !project.exists(&format!("{dir}.pnp.cjs"))?
        {
            return Err(format!("缺少项目依赖，请先在 {root} 执行 {program} install。").into());
        }
        match target {
            "uni-weixin" => match layout.output_for("uni-weixin", builtin) {
                Ok(output) => {
                    self.wait_for_tools(
                        &project,
                        &snap,
                        &[(Tool::Weixin, format!("{dir}{output}"), None)],
                    )?;
                }
                Err(reason) => host::notify(
                    NotificationLevel::Warning,
                    "无法定位微信产物目录",
                    &format!("{reason}。编译完成后请按 Run 日志手动导入产物。"),
                ),
            },
            "uni-alipay" => match layout.output_for("uni-alipay", builtin) {
                Ok(output) => {
                    self.wait_for_tools(
                        &project,
                        &snap,
                        &[(Tool::Alipay, format!("{dir}{output}"), None)],
                    )?;
                }
                Err(reason) => host::notify(
                    NotificationLevel::Warning,
                    "无法定位支付宝产物目录",
                    &format!("{reason}。编译完成后请按 Run 日志手动导入产物。"),
                ),
            },
            "uni-both" => {
                let mut targets = Vec::new();
                let mut problems = Vec::new();
                for (tool, id, marker) in [
                    (Tool::Weixin, "uni-weixin", Some("mp-weixin")),
                    (Tool::Alipay, "uni-alipay", Some("mp-alipay")),
                ] {
                    match layout.output_for(id, false) {
                        Ok(output) => {
                            targets.push((tool, format!("{dir}{output}"), marker));
                        }
                        Err(err) => problems.push(format!("{}：{err}", tool.target_name())),
                    }
                }
                if !problems.is_empty() {
                    host::notify(
                        NotificationLevel::Warning,
                        "无法定位双端产物目录",
                        &format!(
                            "{}\n编译完成后请按 Run 日志手动导入对应产物。",
                            problems.join("\n")
                        ),
                    );
                }
                if !targets.is_empty() {
                    self.wait_for_tools(&project, &snap, &targets)?;
                }
            }
            _ => {}
        }
        // 发布前显示默认产物位置；无法可靠解析自定义目录时提示以编译器输出为准。
        if target.starts_with("uni-build-") {
            let message = match layout.output_for(target, builtin) {
                Ok(output) => {
                    format!("默认产物目录：{root}/{output}。以编译器输出为准。")
                }
                Err(reason) => format!("{reason}。以编译器输出的产物目录为准。"),
            };
            host::notify(NotificationLevel::Info, "本地构建", &message);
        }
        Ok(Some(
            json!({"command":program,"args":args,"cwd":root}).to_string(),
        ))
    }
}
register_plugin!(
    UniApp,
    run_configurations,
    language_features,
    views,
    hover,
    providers
);
#[cfg(test)]
mod tests;
