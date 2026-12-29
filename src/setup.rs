//! 用当前项目和宿主授予的权限引导用户，所有授权仍由 OpenIDEA 保存。
use crate::{HX_NODE, Layout, UniApp, compiler_args};
use openidea_plugin::{Error, Invocation, NotificationAction, NotificationLevel, Project, host};

/// 返回权限面板上的工具名称、用户看得懂的用途和具体要选的文件。
fn tool_info(program: &str) -> (&str, &str) {
    match program {
        HX_NODE => (
            "uni-app 独立编译器",
            "选择 HBuilderX 安装目录中的 plugins/node/node.exe（macOS 选内置的 plugins/node/node）。",
        ),
        "wechat-cli" => (
            "微信开发者工具",
            "Windows 选微信开发者工具安装目录的 cli.bat，macOS 选应用内 Contents/MacOS/cli。",
        ),
        "alipay-cli" => (
            "支付宝开发者工具",
            "选择支付宝小程序开发者工具的启动文件，macOS 选应用内 Contents/MacOS/小程序开发者工具。",
        ),
        "npm" => (
            "npm",
            "已有正确路径就直接勾选。手动配置时，Windows 选 Node.js 目录的 npm.cmd，其他系统选 npm。",
        ),
        "pnpm" => (
            "pnpm",
            "已有正确路径就直接勾选。手动配置时，Windows 选 pnpm.cmd，其他系统选 pnpm。",
        ),
        "yarn" => (
            "Yarn",
            "已有正确路径就直接勾选。手动配置时，Windows 选 yarn.cmd，其他系统选 yarn。",
        ),
        _ => (
            "包管理器",
            "项目的 packageManager 需要使用 npm、pnpm 或 yarn。",
        ),
    }
}

impl UniApp {
    /// 正常结果通过插件通知反馈，避免把成功检查计为命令错误；缺失配置才作为页内错误提示。
    fn report(&self, title: &str, lines: Vec<String>, ok: bool) -> Result<Option<String>, Error> {
        let body = lines.join("\n");
        if ok {
            host::notify(NotificationLevel::Info, title, &body);
            Ok(None)
        } else {
            Err(Error::Invalid(body))
        }
    }

    /// 原生设置按钮读取本页刚保存的选择。“自动”只检查当前项目的主要工具。
    pub(super) fn runtime_page_action(
        &self,
        id: &str,
        ctx: &Invocation,
    ) -> Result<Option<String>, Error> {
        let project = ctx.project().or_else(host::invoking_project);
        if id == "wechat-report" || id == "alipay-report" {
            let wechat = id == "wechat-report";
            let project = project
                .as_ref()
                .ok_or("请先打开并信任一个 uni-app 工程。")?;
            let layout = Layout::resolve(project, ctx, None)?;
            let target = if wechat { "uni-weixin" } else { "uni-alipay" };
            // 编译和自动打开分别检查。即使缺少编译器，也一次列出对应工具的配置问题。
            let command = layout.command(target, project);
            // 其他平台可能声明了脚本。仅当前目标实际使用包管理器时才要求安装依赖。
            let needs_dependencies = matches!(&command, Ok((program, _)) if program != HX_NODE);
            let compile = command
                .and_then(|(program, args)| {
                    if program == HX_NODE
                        && self.grants.iter().any(|g| g == "process:hbuilderx-node")
                    {
                        check_compiler(project, &args)?;
                        Ok("✓ 独立编译器可用，无需启动 HBuilderX。".to_owned())
                    } else {
                        self.check_tool(Some(project), &program, Some(&layout))
                    }
                })
                .unwrap_or_else(|err| err.to_string());
            let mut issues = Vec::new();
            let mut ready = Vec::new();
            if compile.starts_with('✓') {
                if compile.contains("独立编译器") {
                    ready.push("独立编译器可用".to_owned());
                } else {
                    ready.push(format!("{} 项目脚本与依赖可用", layout.manager));
                }
            } else {
                issues.push(compile);
            }
            if needs_dependencies
                && !project.exists(&format!("{}node_modules", layout.dir))?
                && !project.exists(&format!("{}.pnp.cjs", layout.dir))?
            {
                issues.push(format!(
                    "缺少依赖，请在工程目录执行 {} install。",
                    layout.manager
                ));
            }
            if wechat {
                if let Some(issue) = self.wechat_cli_issue(project) {
                    issues.push(issue);
                } else {
                    ready.push("微信开发者工具 CLI 可用".to_owned());
                }
            } else if let Some(issue) = self.alipay_cli_issue() {
                issues.push(issue);
            } else {
                ready.push("支付宝开发者工具已授权，启动尚未验证".to_owned());
            }
            if self.grants.iter().any(|g| g == "run.output") {
                ready.push("自动打开日志已授权".to_owned());
            } else {
                issues.push("自动打开还需在插件权限页勾选 run.output。".to_owned());
            }
            let name = if wechat { "微信" } else { "支付宝" };
            if issues.is_empty() {
                let mut lines = vec![if wechat {
                    format!("✓ 微信运行环境已就绪，可以直接运行。{}。", ready.join("、"))
                } else {
                    format!(
                        "✓ 支付宝运行环境已配置，可以开始编译。{}。",
                        ready.join("、")
                    )
                }];
                if wechat {
                    lines.push("请在微信开发者工具中确认「设置 → 安全 → 服务端口」已开启。".into());
                }
                return self.report(&format!("{name}运行环境检查通过"), lines, true);
            }
            let mut lines = vec![
                format!("{name}运行环境需要处理："),
                format!("工程：{}", layout.root),
            ];
            lines.extend(issues);
            if wechat {
                lines.push("请在微信开发者工具中确认「设置 → 安全 → 服务端口」已开启。".into());
            }
            return Err(Error::Invalid(lines.join("\n")));
        }
        // 升级后沿用旧设置的用户自动切换到内置 Node。
        let selected = match host::setting_string("runtimeTool").as_deref() {
            Some("hbuilderx-cli") => HX_NODE.to_owned(),
            Some(tool) => tool.to_owned(),
            None => "auto".into(),
        };
        // 自动识别与 Node 检查共用一次选择，避免检查时重复询问或读取其他工程。
        let layout = if selected == "auto"
            || (selected == HX_NODE
                && matches!(id, "runtime-report" | "runtime-bind")
                && self.grants.contains(&format!("process:{HX_NODE}")))
        {
            let project = project
                .as_ref()
                .ok_or_else(|| Error::Invalid("请打开 uni-app 项目，或在本页指定工具。".into()))?;
            Some(Layout::resolve(project, ctx, None)?)
        } else {
            None
        };
        let program = if selected == "auto" {
            match &layout {
                Some(layout) if layout.cli => layout.manager.clone(),
                _ => HX_NODE.into(),
            }
        } else {
            selected
        };
        if !matches!(
            program.as_str(),
            HX_NODE | "wechat-cli" | "alipay-cli" | "npm" | "pnpm" | "yarn"
        ) {
            return Err(Error::Invalid(format!(
                "无法识别工具 {program}。请从本页列表中选择工具。"
            )));
        }
        if id == "runtime-bind" {
            let (name, help) = tool_info(&program);
            host::open_permissions()?;
            let configured = if program == "wechat-cli" {
                project
                    .as_ref()
                    .is_some_and(|p| self.wechat_cli_issue(p).is_none())
            } else if program == "alipay-cli" {
                self.alipay_cli_issue().is_none()
            } else {
                project.as_ref().is_some_and(|p| {
                    self.check_tool(Some(p), &program, layout.as_ref())
                        .map(|r| r.starts_with('✓'))
                        .unwrap_or(false)
                })
            };
            if configured {
                let message = if program == "alipay-cli" {
                    format!(
                        "✓ {name} 已授权，启动尚未验证；无需重复绑定。如需确认程序文件，可在权限页 process:{program} 一行查看。"
                    )
                } else {
                    format!("✓ {name} 已可用，无需重复绑定。")
                };
                return self.report("工具已经配置", vec![message], true);
            }
            return Err(Error::Invalid(format!(
                "需要绑定：{name} 尚未配置程序文件。\n在“插件 → 已安装 → Uniapp Support”的 process:{program} 一行点“选择可执行文件…”。{help}"
            )));
        }
        let report = match self.check_tool(project.as_ref(), &program, layout.as_ref()) {
            Ok(report) => report,
            Err(err) => return Err(Error::Invalid(err.to_string())),
        };
        if report.starts_with('✓') {
            self.report("工具检查通过", vec![report], true)
        } else {
            Err(Error::Invalid(report))
        }
    }

    /// 支付宝工具没有可查询版本的 CLI，授权后由启动失败信息提示重新绑定文件。
    pub(super) fn alipay_cli_issue(&self) -> Option<String> {
        if self.grants.iter().any(|g| g == "process:alipay-cli") {
            return None;
        }
        let (_, help) = tool_info("alipay-cli");
        Some(format!("请授权 process:alipay-cli 并绑定程序。{help}"))
    }

    /// 勾选权限后仍可能没有绑定文件。验证微信特有的项目选项，不打开项目或改动端口。
    pub(super) fn wechat_cli_issue(&self, project: &Project) -> Option<String> {
        let (_, help) = tool_info("wechat-cli");
        if !self.grants.iter().any(|g| g == "process:wechat-cli") {
            return Some(format!("请授权 process:wechat-cli 并绑定程序。{help}"));
        }
        let reason =
            match project.run_process("wechat-cli", &["open".into(), "--help".into()], None) {
                Ok(result)
                    if result.status == Some(0)
                        && (result.stdout.contains("--project")
                            || result.stderr.contains("--project")) =>
                {
                    return None;
                }
                Ok(_) => "所选程序未提供微信 open --project 命令".to_owned(),
                Err(err) if needs_executable(&err, "wechat-cli") => {
                    "已勾选权限，但未绑定可用文件".to_owned()
                }
                Err(err) => format!("无法执行微信 CLI（{err}）"),
            };
        Some(format!(
            "process:wechat-cli：{reason}。点“选择可执行文件…”重新绑定。{help}"
        ))
    }

    /// 帮助或版本命令只检查选中的工具。检查失败时保留进程输出供面板显示。
    fn check_tool(
        &self,
        project: Option<&Project>,
        program: &str,
        layout: Option<&Layout>,
    ) -> Result<String, Error> {
        let (name, help) = tool_info(program);
        if program == "wechat-cli" {
            let project = project.ok_or("请先打开并信任一个项目。")?;
            return Ok(self
                .wechat_cli_issue(project)
                .unwrap_or_else(|| "✓ 微信开发者工具 CLI 可以使用。".into()));
        }
        if program == "alipay-cli" {
            return Ok(self.alipay_cli_issue().unwrap_or_else(|| {
                "✓ 已授权 process:alipay-cli，启动尚未验证（首次编译后会尝试打开支付宝开发者工具）。".into()
            }));
        }
        if self.grants.contains(&format!("process:{program}")) {
            let argument = "--version";
            let project = project.ok_or_else(|| {
                Error::Invalid(format!("请先打开并信任一个项目，再检查 {name}。"))
            })?;
            if program == HX_NODE {
                check_compiler(
                    project,
                    &compiler_args(project, layout.ok_or("请先选择 uni-app 工程。")?, "uni-web")?,
                )?;
                return Ok(format!("✓ 检查通过：{name} 可以使用。"));
            }
            match project.run_process(program, &[argument.into()], None) {
                Ok(result) if result.status == Some(0) => {
                    return Ok(format!("✓ 检查通过：{name} 可以使用。"));
                }
                Ok(result) => {
                    return Err(format!(
                        "{name} 检查失败。{}\n{}",
                        result.stderr.trim(),
                        result.stdout.trim()
                    )
                    .into());
                }
                Err(error) if needs_executable(&error, program) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(format!(
            "需要配置：{name} 尚未绑定可用的程序文件。点“选择程序文件…”后，在 process:{program} 一行选择文件。{help}"
        ))
    }

    /// 未授权时给出当前目标所需工具和可直接点击的入口；已授权的运行不弹提示。
    pub(super) fn require_tool(&self, program: &str, purpose: &str) -> Result<(), Error> {
        if self.grants.contains(&format!("process:{program}")) {
            return Ok(());
        }
        let (name, help) = tool_info(program);
        let message =
            format!("{purpose}需要 {name}。在 process:{program} 一项授权，{help}完成后重新运行。");
        Err(permission_tip(message))
    }
}

/// 使用与运行一致的 Node 和参数检查编译入口，检查模式不加载或启动编译服务。
pub(super) fn check_compiler(project: &Project, args: &[String]) -> Result<(), Error> {
    let mut args = args.to_vec();
    args.push("check".into());
    let (_, help) = tool_info(HX_NODE);
    let result = project.run_process(HX_NODE, &args, None).map_err(|err| {
        if needs_executable(&err, HX_NODE) {
            Error::Invalid(format!(
                "需要配置：uni-app 独立编译器。请在 process:hbuilderx-node 一行点“选择可执行文件…”。{help}"
            ))
        } else {
            err
        }
    })?;
    if result.status != Some(0) || !result.stdout.contains("uni-app 编译器：") {
        return Err(Error::Invalid(format!(
            "uni-app 编译器检查失败。{help}\n{}",
            result.stderr.trim()
        )));
    }
    Ok(())
}

/// 区分宿主找不到已批准的程序和工具自身运行失败，保留后者的原始诊断。
pub(super) fn needs_executable(error: &Error, program: &str) -> bool {
    match error {
        Error::Failed(message) => {
            message.contains("was not found on PATH when this permission was allowed")
        }
        Error::Denied(message) => {
            message.starts_with(&format!("process:{program}:"))
                || message == &format!("process:{program}")
        }
        _ => false,
    }
}

/// 同时保留 Run 控制台的错误和可点击的修复入口，覆盖工具迁移后路径失效的情况。
pub(super) fn permission_tip(message: String) -> Error {
    let _ = host::notify_with_actions(
        NotificationLevel::Warning,
        "配置运行工具",
        &message,
        &[NotificationAction::new("前往工具授权", "permissions")],
    );
    Error::Failed(message)
}

use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use serde_json::{Value, json};

impl Views for UniApp {
    /// 对话框的可见内容来自随安装包分发的 HTML。
    fn render(&mut self, view: &str, _: Option<Viewport>, _: &Invocation) -> Result<View, Error> {
        if view != "environment" {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::message("Uniapp Support 运行环境"))
    }

    /// 将每次操作的结果送回发起操作的面板，避免依赖其他窗口的通知或选择器。
    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if !matches!(view, "environment" | "target") {
            return Err(Error::NotFound(view.into()));
        }
        let ViewEvent::Message(raw) = event else {
            return Ok(());
        };
        let request: Value =
            serde_json::from_str(&raw).map_err(|_| Error::Invalid("无效的面板请求".into()))?;
        let result = (|| -> Result<Value, Error> {
            let project = ctx
                .project()
                .or_else(host::invoking_project)
                .ok_or("请先打开 uni-app 项目。")?;
            // 使用宿主的原生文件选择器，只把路径传回配置页，取消时保留原选择。
            if view == "target" {
                if request["op"] == "choose-apk" {
                    let dialog = openidea_plugin::FileDialog {
                        filters: vec![openidea_plugin::FileFilter {
                            name: "Android 调试基座".into(),
                            extensions: vec!["apk".into()],
                        }],
                        ..Default::default()
                    };
                    return Ok(json!({"apk":host::pick_file("选择自定义基座 APK", &dialog)?}));
                }
                if request["op"] != "android-devices" {
                    return Err(Error::Invalid("未知的运行配置操作".into()));
                }
                self.require_tool(HX_NODE, "读取 Android 设备")?;
                // 仅自定义基座依赖工程路径，和实际启动使用相同的工作目录解析规则。
                let layout = if request["androidBase"] == "custom" {
                    Some(Layout::resolve(
                        &project,
                        ctx,
                        Some(request["cwd"].as_str().unwrap_or("")),
                    )?)
                } else {
                    None
                };
                return crate::scan_android(&project, layout.as_ref(), &request);
            }
            // 面板首次加载时选工程，后续操作沿用这次选择，避免焦点变化导致检查其他工程。
            let layout = Layout::resolve(&project, ctx, request["cwd"].as_str())?;
            let mut programs = vec![];
            if layout.cli {
                if !matches!(layout.manager.as_str(), "npm" | "pnpm" | "yarn") {
                    return Err(format!(
                        "当前项目指定了 {}。请在运行环境设置中选择 npm、pnpm 或 Yarn。",
                        layout.manager
                    )
                    .into());
                }
                programs.push(layout.manager.as_str());
            } else {
                programs.push(HX_NODE);
            }
            if layout.cli {
                programs.push(HX_NODE);
            }
            programs.push("wechat-cli");
            programs.push("alipay-cli");
            if request["op"] == "load" {
                let tools: Vec<_> = programs
                    .iter()
                    .map(|program| {
                        let (name, help) = tool_info(program);
                        json!({"id":program,"name":name,"help":help})
                    })
                    .collect();
                return Ok(json!({"tools":tools, "cwd":layout.root}));
            }
            let program = request["tool"]
                .as_str()
                .filter(|v| programs.contains(v))
                .ok_or("请选择当前项目中的工具。")?;
            match request["op"].as_str() {
                Some("check") => {
                    Ok(json!({"message":self.check_tool(Some(&project), program, Some(&layout))?}))
                }
                Some("choose") => {
                    host::open_permissions()?;
                    Ok(
                        json!({"message":format!("在授权页的 process:{program} 一行选择文件。确认后，回到这里点“检查工具”。")}),
                    )
                }
                _ => Err(Error::Invalid("未知的运行环境操作".into())),
            }
        })();
        let mut reply = result.unwrap_or_else(|err| json!({"message":err.to_string()}));
        reply["seq"] = request["seq"].clone();
        host::post_view_message(view, &reply.to_string())
    }
}
