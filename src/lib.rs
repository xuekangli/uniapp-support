//! uni-app 工程检测、运行前检查和 OpenIDEA 扩展入口。
mod api_hover;
mod components;
mod events;
mod pages;
mod setup;
mod styles;
mod symbols;
mod workspace;
use openidea_plugin::{
    Context, Error, Invocation, NotificationLevel, PickItem, Plugin, PluginRunConfiguration,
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

const H5_NODE: &str = "hbuilderx-node";

/// 将版本和项目目录作为独立参数传入固定启动脚本，兼容带 BOM、注释的 manifest。
fn h5_args(project: &Project, layout: &Layout) -> Result<Vec<String>, Error> {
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
        return Err(format!("H5 编译暂不支持 vueVersion={version}。").into());
    }
    Ok(vec![
        "-e".into(),
        include_str!("standalone-h5.cjs").into(),
        "--".into(),
        version.into(),
        layout.root.clone(),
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
        let root = &self.root;
        if !self.cli && id == "uni-web" {
            return Ok((H5_NODE.into(), h5_args(project, self)?));
        }
        let (verb, platform, script) = match id {
            "uni-web" => ("launch", "web", "dev:h5"),
            "uni-weixin" => ("launch", "mp-weixin", "dev:mp-weixin"),
            "uni-android" => ("launch", "app-android", ""),
            "uni-build-web" => ("publish", "web", "build:h5"),
            "uni-build-weixin" => ("publish", "mp-weixin", "build:mp-weixin"),
            "uni-build-android" => (
                "publish",
                "app-android",
                if self.scripts["build:app"].is_string() {
                    "build:app"
                } else {
                    "build:app-plus"
                },
            ),
            _ => return Err("未知 uni-app 运行目标。".into()),
        };
        if self.cli && !script.is_empty() {
            if !matches!(self.manager.as_str(), "npm" | "pnpm" | "yarn") {
                return Err(format!(
                    "不支持 packageManager={}；首版支持 npm、pnpm、yarn。",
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
            return Ok((self.manager.clone(), vec!["run".into(), script.into()]));
        }
        let mut args = vec![verb, platform, "--project", root];
        if verb == "publish" {
            args.extend(match platform {
                "web" => ["--webHosting", "false"],
                "mp-weixin" => ["--upload", "false"],
                _ => ["--type", "appResource"],
            });
        }
        Ok((
            "hbuilderx-cli".into(),
            args.into_iter().map(String::from).collect(),
        ))
    }
}

impl RunConfigurations for UniApp {
    /// 配置枚举只读项目文件；工具检查、导入、设备交互均延迟到启动时。
    fn configurations(&mut self, root: &str) -> Vec<PluginRunConfiguration> {
        let Some(project) = host::project_of(root) else {
            return vec![];
        };
        let Ok(layout) = Layout::detect(&project, "") else {
            return vec![];
        };
        TARGETS
            .iter()
            // 根布局的内置编译器由清单提供；项目脚本使用独立 ID 和自己的程序授权。
            .filter(|(id, _)| *id != "uni-web" || layout.cli)
            .map(|&(id, title)| {
                // 保留缺脚本的目标，以便用户点击时得到具体错误。
                let (program, args) = layout
                    .command(id, &project)
                    .unwrap_or_else(|_| ("npm".into(), vec![]));
                PluginRunConfiguration {
                    id: if id == "uni-web" {
                        "uni-web-script"
                    } else {
                        id
                    }
                    .into(),
                    name: if id == "uni-web" {
                        "Uniapp Support · 运行 H5（项目脚本）".into()
                    } else {
                        format!("Uniapp Support · {title}")
                    },
                    program,
                    args,
                    ..Default::default()
                }
            })
            .collect()
    }
}

/// HBuilderX 在 JSON 前附加时间戳，按行解析以免把编译日志误当数据。
fn hx_json(raw: &str) -> Option<Value> {
    raw.lines()
        .rev()
        .find_map(|line| serde_json::from_str(line.get(line.find('{')?..)?).ok())
}

/// 预检使用已授权的固定程序，长时间运行的编译器始终交给 IDE 的 Run 窗口管理。
fn hx(project: &Project, args: &[&str]) -> Result<String, Error> {
    let result = project.run_process("hbuilderx-cli",&args.iter().map(|s|s.to_string()).collect::<Vec<_>>(),None)
        .map_err(|error| {
            if setup::needs_executable(&error, "hbuilderx-cli") {
                setup::permission_tip("请重新选择 HBuilderX 程序文件。在 HBuilderX 一行点“选择可执行文件…”，选择安装目录里的 cli.exe（macOS 选 Contents/MacOS/cli），然后重新运行。".into())
            } else {
                error
            }
        })?;
    let output = format!("{}\n{}", result.stdout, result.stderr);
    if result.status != Some(0) || output.contains("此功能需要先登录") {
        return Err(format!("HBuilderX：{}", output.trim()).into());
    }
    Ok(output)
}

/// HBuilderX 的设备列表含 udid 与显示名称，选择器只返回列表里的设备 ID。
fn android_device(raw: &str) -> Result<String, Error> {
    let data = hx_json(raw)
        .ok_or("HBuilderX 未返回设备 JSON，请升级到支持 devices list --json true 的版本。")?;
    if data["success"] != true {
        return Err(data["error"]
            .as_str()
            .unwrap_or("无法读取 Android 设备列表。")
            .into());
    }
    let devices = data["devices"]
        .as_array()
        .ok_or("HBuilderX 返回了无效设备列表。")?;
    let items: Vec<_> = devices
        .iter()
        .filter_map(|d| {
            let key = d["udid"].as_str().filter(|s| !s.is_empty())?;
            Some(PickItem::new(key, d["name"].as_str().unwrap_or(key)).description(key))
        })
        .collect();
    if let Some(preferred) = host::setting_string("androidDevice") {
        let serial = preferred.trim();
        if !serial.is_empty() {
            return items.iter().find(|device| device.key == serial).map(|device| device.key.clone())
                .ok_or_else(|| format!("首选 Android 设备 {serial} 未连接。请连接设备，或在 Uniapp Support → 高级设置清空设备序列号。").into());
        }
    }
    match items.as_slice() {
        [] => {
            Err("未发现可用 Android 设备。请启动模拟器或连接手机、打开 USB 调试并接受授权。".into())
        }
        [only] => Ok(only.key.clone()),
        _ => host::pick("选择 Android 设备", &items)?.ok_or(Error::Cancelled),
    }
}

impl Plugin for UniApp {
    /// 记录 OpenIDEA 已核准的能力，无需运行外部程序探测权限。
    fn activate(&mut self, ctx: &Context) -> Result<(), Error> {
        self.grants.clone_from(&ctx.capabilities);
        Ok(())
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
        if matches!(id, "runtime-report" | "runtime-bind") {
            return self.runtime_page_action(id, ctx);
        }
        if matches!(id, "tools" | "check-tools") {
            // 保留早期版本的命令入口；原生设置页的检查独立执行。
            host::reveal_view("environment")?;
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
            "wechat" => Layout::resolve(&project, ctx, None)?,
            "run-h5" => Layout::detect(&project, "")?,
            _ => return Err(Error::NotFound(id.into())),
        };
        let root = &layout.root;
        let dir = &layout.dir;
        if id == "run-h5" {
            // 清单注册的入口在进程授权后立即可用，沿用原生 Run 窗口和停止按钮。
            self.require_tool(H5_NODE, "运行 H5")?;
            host::start_run("uni-web", &h5_args(&project, &layout)?, false)?;
            return Ok(None);
        }
        let wx_dir = if layout.cli {
            "dist/dev/mp-weixin"
        } else {
            "unpackage/dist/dev/mp-weixin"
        };
        if id == "wechat" {
            if !project.exists(&format!("{dir}{wx_dir}/app.json"))? {
                return Err(
                    format!("请先运行微信小程序，等待生成 {dir}{wx_dir}/app.json。").into(),
                );
            }
            self.require_tool("wechat-cli", "打开微信开发者工具")?;
            let wx_path = format!("{root}/{wx_dir}");
            host::open_terminal(
                "微信开发者工具",
                "wechat-cli",
                &["open".into(), "--project".into(), wx_path.clone()],
            )
            .map_err(|e| {
                setup::permission_tip(format!("请为 wechat-cli 选择微信开发者工具的 cli.bat（macOS 为 cli），或手动导入 {wx_path}。{e}"))
            })?;
            return Ok(None);
        }
        let detected = snap["id"]
            .as_str()
            .and_then(|id| id.strip_prefix("plugin:lixuekang.uniapp:"));
        let target = snap["params"]["uniTarget"]
            .as_str()
            .or(detected)
            .unwrap_or("uni-web");
        let target = if target == "uni-web-script" {
            "uni-web"
        } else {
            target
        };
        // 对自动检测的根布局入口，宿主会按清单固定使用内置 Node。根布局 CLI
        // 工程也可以显式选择这个入口；其“项目脚本”和用户保存的配置仍使用包管理器。
        let builtin_h5 =
            detected == Some("uni-web") && snap["detected"] == true && target == "uni-web";
        let (program, mut args) = if builtin_h5 {
            (H5_NODE.into(), h5_args(&project, &layout)?)
        } else {
            layout.command(target, &project)?
        };
        let title = TARGETS
            .iter()
            .find(|(id, _)| *id == target)
            .map(|(_, title)| *title)
            .unwrap_or(target);
        self.require_tool(&program, title)?;
        if program == H5_NODE {
            // 短检查能在 Run 中报告绑错 Node 或缺少编译器；开发服务交给宿主管理。
            setup::check_h5_node(&project, &args)?;
        } else if program == "hbuilderx-cli" {
            hx(&project, &["project", "open", "--path", root])?;
            if target == "uni-android" {
                let serial = android_device(&hx(
                    &project,
                    &["devices", "list", "--platform", "android", "--json", "true"],
                )?)?;
                args.extend(["--deviceId".into(), serial]);
            }
            if target == "uni-weixin" {
                let check = hx(
                    &project,
                    &["launch", "devtools-check", "--platform", "mp-weixin"],
                )?;
                if !hx_json(&check).is_some_and(|data| data["succ"] == true) {
                    args.extend(["--compile".into(), "true".into()]);
                    host::notify(
                        NotificationLevel::Warning,
                        "微信开发者工具未配置",
                        &format!("先编译，完成后手动导入 {root}/{wx_dir}"),
                    );
                }
            }
        } else if !project.exists(&format!("{dir}node_modules"))?
            && !project.exists(&format!("{dir}.pnp.cjs"))?
        {
            return Err(format!("缺少项目依赖，请先在 {root} 执行 {program} install。").into());
        }
        if layout.cli && target == "uni-weixin" {
            host::notify(
                NotificationLevel::Info,
                "微信小程序监听编译",
                &format!("首次编译完成后，从工具菜单打开微信开发者工具，或导入 {root}/{wx_dir}。"),
            );
        }
        // 发布前显示默认产物位置；自定义脚本的实际路径由编译器打印。
        if target.starts_with("uni-build-") {
            let output = match (layout.cli, target) {
                (true, "uni-build-web") => "dist/build/h5",
                (true, "uni-build-weixin") => "dist/build/mp-weixin",
                (true, _) if layout.scripts["build:app"].is_string() => "dist/build/app",
                (true, _) => "dist/build/app-plus",
                (false, "uni-build-web") => "unpackage/dist/build/h5",
                (false, "uni-build-weixin") => "unpackage/dist/build/mp-weixin",
                (false, _) => "unpackage/resources",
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
