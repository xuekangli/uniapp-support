//! uni-app 工程检测、运行前检查和 OpenIDEA 扩展入口。
mod api_hover;
mod components;
mod events;
mod pages;
mod setup;
mod styles;
mod symbols;
mod wechat;
mod workspace;
use openidea_plugin::{
    Context, Error, Event, Invocation, NotificationLevel, PickItem, Plugin, PluginRunConfiguration,
    Project, RunConfigurations, host, register_plugin,
};
use serde_json::{Value, json};

const TARGETS: [(&str, &str); 6] = [
    ("uni-web", "运行 H5"),
    ("uni-weixin", "运行微信小程序"),
    ("uni-android", "运行 Android"),
    ("uni-build-web", "构建 Web 静态文件"),
    ("uni-build-weixin", "构建微信小程序代码"),
    ("uni-build-android", "构建 Android 本地资源"),
];

#[derive(Default)]
pub struct UniApp {
    // 宿主在授权变更后重建插件实例；保留本次激活时的实际授权。
    grants: Vec<String>,
    // 宿主重载会丢弃动态脚本入口。只为本次实例成功枚举过的项目使用对应包管理器。
    script_managers: std::collections::HashMap<String, String>,
    // 等待编译结果的运行与工作区绑定，避免并行运行打开另一个项目的产物。
    wechat: Vec<wechat::Pending>,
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
        let uni_script = scripts.as_object().is_some_and(|scripts| {
            scripts.keys().any(|k| {
                matches!(
                    k.as_str(),
                    "dev:h5"
                        | "build:h5"
                        | "dev:mp-weixin"
                        | "build:mp-weixin"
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

    /// 生成实际运行的参数数组。所有平台名、选项和脚本名均来自固定表。
    fn command(&self, id: &str, project: &Project) -> Result<(String, Vec<String>), Error> {
        // HBuilderX 工程全部由内置 Node 运行。Android 调试也使用同一安装中的基座同步模块。
        if !self.cli || id == "uni-android" {
            if !TARGETS.iter().any(|(target, _)| *target == id) {
                return Err("未知 uni-app 运行目标。".into());
            }
            return Ok((HX_NODE.into(), compiler_args(project, self, id)?));
        }
        let script = match id {
            "uni-web" => "dev:h5",
            "uni-weixin" => "dev:mp-weixin",
            "uni-build-web" => "build:h5",
            "uni-build-weixin" => "build:mp-weixin",
            "uni-build-android" if self.scripts["build:app"].is_string() => "build:app",
            "uni-build-android" => "build:app-plus",
            _ => return Err("未知 uni-app 运行目标。".into()),
        };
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
}

impl RunConfigurations for UniApp {
    /// 配置枚举只读项目文件；工具检查、设备交互均延迟到启动时。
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
            .map(|&(id, title)| {
                // 项目脚本单独命名，防止宿主把 npm 参数交给同名的内置 Node 入口。
                let (program, args) = layout.command(id, &project).unwrap_or_else(|_| {
                    let manager = match layout.manager.as_str() {
                        "pnpm" | "yarn" => layout.manager.as_str(),
                        _ => "npm",
                    };
                    (manager.into(), vec![])
                });
                PluginRunConfiguration {
                    id: format!("{id}-script"),
                    name: format!("Uniapp Support · {title}（项目脚本）"),
                    program,
                    args,
                    ..Default::default()
                }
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

    /// 根据本次运行的编译结果打开微信开发者工具，停止或重启时清理待处理记录。
    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let project = ctx.project().or_else(host::invoking_project);
        let root = project.as_ref().and_then(|p| p.root().ok());
        for event in events {
            if let Event::Timer(timer) = event {
                self.wechat.retain(|p| &p.timer != timer);
            } else if let (Some(project), Some(root)) = (&project, &root) {
                wechat::handle(&mut self.wechat, event, project, root);
            }
        }
        if self.wechat.is_empty() {
            wechat::unsubscribe();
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
        if matches!(id, "runtime-report" | "runtime-bind" | "wechat-report") {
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
            "wechat" | "create-wechat" => Layout::resolve(&project, ctx, None)?,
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
        if id == "create-wechat" {
            // 只响应用户主动新建。由宿主分配新 ID，保留已经调整过的配置及环境变量。
            let name = root.rsplit('/').next().unwrap_or(root);
            let saved = host::upsert_run_configuration(&openidea_plugin::RunConfigDraft {
                type_id: "target".into(),
                name: format!("{name} · 运行微信小程序"),
                cwd: Some(root.clone()),
                params: vec![("uniTarget".into(), "uni-weixin".into())],
                ..Default::default()
            })?;
            host::open_edit_configurations(Some(&saved))?;
            return Ok(None);
        }
        let builtin_wx = "unpackage/dist/dev/mp-weixin";
        let script_wx = "dist/dev/mp-weixin";
        if id == "wechat" {
            // 根布局也能通过项目脚本编译。如果两个目录都存在，先让用户确认要打开的产物。
            let mut outputs = Vec::new();
            for path in [builtin_wx, script_wx] {
                if (path == builtin_wx || layout.cli)
                    && project.exists(&format!("{dir}{path}/app.json"))?
                {
                    outputs.push(PickItem::new(path, path));
                }
            }
            let wx_dir = match outputs.as_slice() {
                [] => {
                    return Err(format!(
                        "请先运行微信小程序，等待生成 {dir}{}/app.json。",
                        if layout.cli { script_wx } else { builtin_wx }
                    )
                    .into());
                }
                [only] => only.key.clone(),
                _ => host::pick("选择微信开发产物", &outputs)?.ok_or(Error::Cancelled)?,
            };
            self.require_tool("wechat-cli", "打开微信开发者工具")?;
            let wx_path = format!("{root}/{wx_dir}");
            wechat::open(&wx_path)?;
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
        let builtin = automatic.is_some() && !script;
        let previous = snap["command"].as_str().unwrap_or_default();
        // 旧版 CLI 的微信和构建项与新版内置入口同名。保留原有选择意图，提示重新选择。
        if (builtin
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
        let (program, mut args) = if builtin {
            if !TARGETS.iter().any(|(id, _)| *id == target) {
                return Err("未知 uni-app 运行目标。".into());
            }
            (HX_NODE.into(), compiler_args(&project, &layout, target)?)
        } else {
            layout.command(target, &project)?
        };
        let title = TARGETS
            .iter()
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
        if target == "uni-weixin" {
            let output = if program == HX_NODE {
                builtin_wx
            } else {
                script_wx
            };
            self.wait_for_wechat(&project, &snap, &format!("{dir}{output}"))?;
        }
        // 发布前显示默认产物位置；自定义脚本的实际路径由编译器打印。
        if target.starts_with("uni-build-") {
            let output = match (program != HX_NODE, target) {
                (true, "uni-build-web") => "dist/build/h5",
                (true, "uni-build-weixin") => "dist/build/mp-weixin",
                (true, _) if layout.scripts["build:app"].is_string() => "dist/build/app",
                (true, _) => "dist/build/app-plus",
                (false, "uni-build-web") => "unpackage/dist/build/h5",
                (false, "uni-build-weixin") => "unpackage/dist/build/mp-weixin",
                (false, _) => "unpackage/dist/build/app-plus",
            };
            host::notify(
                NotificationLevel::Info,
                "本地构建",
                &format!("默认产物目录：{root}/{output}。以编译器输出为准。"),
            );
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
