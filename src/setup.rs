//! 用当前项目和宿主授予的权限引导用户，所有授权仍由 OpenIDEA 保存。
use crate::{H5_NODE, Layout, UniApp, h5_args};
use openidea_plugin::{Error, Invocation, NotificationAction, NotificationLevel, Project, host};

/// 返回权限面板上的工具名称、用户看得懂的用途和具体要选的文件。
fn tool_info(program: &str) -> (&str, &str) {
    match program {
        H5_NODE => (
            "H5 独立编译器",
            "选择 HBuilderX 安装目录中的 plugins/node/node.exe（macOS 选内置的 plugins/node/node）。",
        ),
        "hbuilderx-cli" => (
            "HBuilderX",
            "选 HBuilderX 安装目录里的 cli.exe；macOS 选 HBuilderX.app/Contents/MacOS/cli。",
        ),
        "wechat-cli" => (
            "微信开发者工具",
            "选微信开发者工具目录里的 cli.bat；macOS 选应用内 Contents/MacOS/cli。",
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
    /// 原生设置按钮读取本页刚保存的选择。“自动”只检查当前项目的主要工具。
    pub(super) fn runtime_page_action(
        &self,
        id: &str,
        ctx: &Invocation,
    ) -> Result<Option<String>, Error> {
        let project = ctx.project().or_else(host::invoking_project);
        let selected = host::setting_string("runtimeTool").unwrap_or_else(|| "auto".into());
        // 自动识别与 Node 检查共用一次选择，避免检查时重复询问或读取其他工程。
        let layout = if selected == "auto"
            || (selected == H5_NODE
                && id == "runtime-report"
                && self.grants.contains(&format!("process:{H5_NODE}")))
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
                _ => H5_NODE.into(),
            }
        } else {
            selected
        };
        if !matches!(
            program.as_str(),
            H5_NODE | "hbuilderx-cli" | "wechat-cli" | "npm" | "pnpm" | "yarn"
        ) {
            return Err(Error::Invalid(format!(
                "无法识别工具 {program}。请从本页列表中选择工具。"
            )));
        }
        if id == "runtime-bind" {
            let (_, help) = tool_info(&program);
            host::open_permissions()?;
            // 若宿主没有切换焦点，仍将操作位置和文件名显示在原按钮旁。
            return Err(Error::Invalid(format!(
                "在“插件 → 已安装 → Uniapp Support”的 process:{program} 一行点“选择可执行文件…”。{help}"
            )));
        }
        let report = self.check_tool(project.as_ref(), &program, layout.as_ref())?;
        // 0.1.58 PageAction 丢弃成功返回值，只把校验消息放在按钮下。使用非故障校验
        // 消息承载这个页面专用的报告，避免反复查看报告计入插件故障数。
        Err(Error::Invalid(report))
    }

    /// 帮助或版本命令只检查选中的工具。检查失败时保留进程输出供面板显示。
    fn check_tool(
        &self,
        project: Option<&Project>,
        program: &str,
        layout: Option<&Layout>,
    ) -> Result<String, Error> {
        let (name, help) = tool_info(program);
        if self.grants.contains(&format!("process:{program}")) {
            let argument = if matches!(program, "hbuilderx-cli" | "wechat-cli") {
                "--help"
            } else {
                "--version"
            };
            let project = project.ok_or_else(|| {
                Error::Invalid(format!("请先打开并信任一个项目，再检查 {name}。"))
            })?;
            if program == H5_NODE {
                check_h5_node(
                    project,
                    &h5_args(project, layout.ok_or("请先选择 uni-app 工程。")?)?,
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
pub(super) fn check_h5_node(project: &Project, args: &[String]) -> Result<(), Error> {
    let mut args = args.to_vec();
    args.push("check".into());
    let (_, help) = tool_info(H5_NODE);
    let result = project.run_process(H5_NODE, &args, None).map_err(|err| {
        if needs_executable(&err, H5_NODE) {
            Error::Invalid(format!(
                "需要配置：H5 独立编译器。请在运行环境点“选择程序文件…”。{help}"
            ))
        } else {
            err
        }
    })?;
    if result.status != Some(0) || !result.stdout.contains("H5 编译器：") {
        return Err(Error::Invalid(format!(
            "H5 编译器检查失败。{help}\n{}",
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
        if view != "environment" {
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
                programs.push(H5_NODE);
            }
            programs.extend(["hbuilderx-cli", "wechat-cli"]);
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
