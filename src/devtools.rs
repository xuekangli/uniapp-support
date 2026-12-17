//! 只在本插件发起的小程序运行首次编译成功后打开对应开发者工具。
use crate::{Tool, UniApp, setup};
use openidea_plugin::{
    Error, Event, EventKind, NotificationAction, NotificationLevel, Project, RunOutputEvent, host,
};
use serde_json::Value;

/// 工作区和配置共同定位待启动项；宿主分配运行编号后只接受对应进程的消息。
pub(super) struct Pending {
    root: String,
    config: String,
    dir: String,
    tool: Tool,
    run: Option<String>,
    tail: String,
    pub(super) timer: String,
}

impl Tool {
    /// 面向用户显示的平台名称。
    pub(super) fn target_name(self) -> &'static str {
        match self {
            Self::Weixin => "微信小程序",
            Self::Alipay => "支付宝小程序",
        }
    }

    /// 自动打开与工具菜单使用相同的校验规则，避免仅凭 app.json 选中半成品。
    pub(super) fn has_output(self, project: &Project, dir: &str) -> Result<bool, Error> {
        for file in self.required_files() {
            if !project.exists(&format!("{dir}/{file}"))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// 判断产物目录是否完整所需的清单文件。
    pub(super) fn required_files(self) -> &'static [&'static str] {
        match self {
            Self::Weixin => &["app.json", "project.config.json"],
            Self::Alipay => &["app.json", "mini.project.json"],
        }
    }
}

/// 工作目录中传给开发者工具的路径统一转换为 file:// URL。
pub(super) fn path_uri(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut out = String::from(if normalized.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in normalized.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// 所有支付宝启动进程共用一个回收计时器，不占用编译日志订阅。
pub(super) const ALIPAY_TIMER: &str = "uni-alipay-process";

/// 使用工具授权的启动程序，路径作为独立参数，兼容中文和空格。
pub(super) fn alipay_command(path: &str) -> host::Command {
    host::Command::new("alipay-cli").args([
        "--",
        "--windowMode",
        "lite",
        "--projectUri",
        &path_uri(path),
        "--volDriverChannelName",
        "HBuilderX",
        "--volDriverLaunchMode",
        "launchOnly",
    ])
}

impl UniApp {
    /// 微信 CLI 在终端显示启动结果。支付宝直接启动图形程序，保留运行窗口的编译日志。
    pub(super) fn open_tool(
        &mut self,
        project: &Project,
        tool: Tool,
        path: &str,
    ) -> Result<(), Error> {
        match tool {
            Tool::Weixin => host::open_terminal(
                "微信开发者工具",
                "wechat-cli",
                &["open".into(), "--project".into(), path.into()],
            )
            .map_err(|e| setup::permission_tip(format!("请为 wechat-cli 选择微信开发者工具目录的 cli.bat（macOS 为 cli），或手动导入 {path}。{e}"))),
            Tool::Alipay => {
                // 已有工具实例时，转交工程的短进程会很快退出。先回收，避免连续运行耗尽宿主句柄。
                self.poll_alipay();
                let child = host::start(&alipay_command(path), Some(project))
                    .map_err(|e| setup::permission_tip(format!("请为 alipay-cli 选择支付宝小程序开发者工具的启动文件（macOS 选应用内 Contents/MacOS/小程序开发者工具），或手动导入 {path}。{e}")))?;
                let _ = child.close_stdin();
                self.alipay_processes.push((child, path.into()));
                let _ = host::schedule(ALIPAY_TIMER, 2_000);
                Ok(())
            }
        }
    }

    /// 非阻塞检查启动结果。工具可能一直运行到用户关闭，不能等待它退出或跟随编译停止。
    pub(super) fn poll_alipay(&mut self) {
        self.alipay_processes.retain(|(child, path)| {
            let reason = match child.poll(64 * 1024) {
                Ok(chunk) => match chunk.status {
                    None => return true,
                    Some(0) => return false,
                    Some(code) => format!("退出码 {code}"),
                },
                Err(error) => error.to_string(),
            };
            host::notify(
                NotificationLevel::Warning,
                "支付宝开发者工具进程异常",
                &format!(
                    "{reason}。请检查工具启动文件，或手动导入 {path}。编译日志见「运行」窗口。"
                ),
            );
            false
        });
        // 工具常驻时降低轮询频率；全部退出后停止计时。
        if !self.alipay_processes.is_empty() {
            let _ = host::schedule(ALIPAY_TIMER, 15_000);
        }
    }
}

/// 只匹配同一行中的编译完成提示，避免拼接不同日志行误判成功。
fn compilation_finished(text: &str) -> bool {
    text.split(['\r', '\n']).any(|line| {
        (line.contains("Build complete.")
            && (line.contains("DONE") || line.contains("Watching for changes")))
            || line.contains("编译完成。正在监听")
            || line.contains("编译成功。正在监听")
    })
}

/// 只保留最近一段输出，避免跨块的完成行丢失又限制内存。
fn trim_tail(tail: &mut String) {
    if tail.len() > 2048 {
        let keep = tail.len() - 2048;
        let mut start = keep;
        while !tail.is_char_boundary(start) {
            start += 1;
        }
        tail.drain(..start);
    }
}

impl UniApp {
    /// 检查选定平台的授权，缺少工具时保留编译并提示手动导入。
    pub(super) fn wait_for_tool(
        &mut self,
        project: &Project,
        snap: &Value,
        tool: Tool,
        dir: String,
    ) -> Result<(), Error> {
        let root = project.root()?;
        let config = crate::detector_id(snap)
            .or_else(|| snap["id"].as_str())
            .unwrap_or_default();
        let mut issues = Vec::new();
        if !self.grants.iter().any(|g| g == "run.output") {
            issues.push("请勾选 run.output，允许识别首次编译成功的提示。".to_owned());
        }
        let issue = match tool {
            Tool::Weixin => self.wechat_cli_issue(project),
            Tool::Alipay => self.alipay_cli_issue(),
        };
        if let Some(issue) = issue {
            issues.push(issue);
        }
        if !issues.is_empty() {
            let path = format!("{root}/{dir}");
            let _ = host::notify_with_actions(
                NotificationLevel::Warning,
                &format!("{}将继续编译，暂不自动打开", tool.target_name()),
                &format!("{}\n配置后重新运行，或手动导入 {path}。", issues.join("\n")),
                &[
                    NotificationAction::new("前往工具授权", "permissions"),
                    NotificationAction::new("运行环境", "setup"),
                ],
            );
            return Ok(());
        }

        // 同一配置如果上次启动被取消，覆盖尚无运行编号的旧请求。
        self.devtools.retain(|p| {
            if p.root == root && p.config == config && p.run.is_none() {
                host::cancel_schedule(&p.timer);
                return false;
            }
            true
        });
        // 宿主最多允许同时存在 16 个计时器。prepare 后未能启动或迟迟没有成功输出时回收订阅。
        let timer = (0..16)
            .map(|i| format!("uni-devtool-{i}"))
            .find(|key| !self.devtools.iter().any(|p| &p.timer == key));
        let ready_timer = timer.filter(|key| {
            !config.is_empty()
                && (!self.devtools.is_empty()
                    || (host::subscribe(EventKind::RunStarted).is_ok()
                        && host::subscribe(EventKind::RunExited).is_ok()
                        && host::subscribe(EventKind::RunOutput).is_ok()))
                && host::schedule(key, 300_000).is_ok()
        });
        if let Some(timer) = ready_timer {
            self.devtools.push(Pending {
                root,
                config: config.into(),
                dir,
                tool,
                run: None,
                tail: String::new(),
                timer,
            });
        } else {
            let path = format!("{root}/{dir}");
            host::notify(
                NotificationLevel::Warning,
                &format!("{}无法启用自动打开", tool.target_name()),
                &format!(
                    "请在编译完成后通过工具菜单打开开发者工具，或按 Run 日志手动导入 {path}。"
                ),
            );
        }
        if self.devtools.is_empty() {
            unsubscribe();
        }
        Ok(())
    }
}

/// 计时器到期仍未匹配到完成信号时回收等待项并提示手动导入位置。
pub(super) fn expire(pending: &mut Vec<Pending>, timer: &str) {
    let Some(index) = pending.iter().position(|p| p.timer == timer) else {
        return;
    };
    // 计时器属于原始工程，即使焦点已经切换也应显示该工程的目录。
    let request = pending.remove(index);
    let path = format!(
        "{}/{}",
        request.root.trim_end_matches(['/', '\\']),
        request.dir
    );
    let name = request.tool.target_name();
    host::notify(
        NotificationLevel::Warning,
        &format!("{name}自动打开超时"),
        &format!(
            "未识别到{name}编译完成信号。请在编译完成后按 Run 日志手动导入 {path}，或通过工具菜单手动打开产物。"
        ),
    );
}

/// 当前没有待打开的工程时，不再接收任何运行日志。
pub(super) fn unsubscribe() {
    for kind in [
        EventKind::RunOutput,
        EventKind::RunStarted,
        EventKind::RunExited,
    ] {
        host::unsubscribe(kind);
    }
}

/// 只处理对应运行的成功行。编译失败后继续等待下一次保存。
pub(super) fn handle(plugin: &mut UniApp, event: &Event, project: &Project, root: &str) {
    let pending = &mut plugin.devtools;
    let Event::Other { kind, data } = event else {
        return;
    };
    match kind.as_str() {
        "run-started" | "run-exited" => {
            let Ok(value) = serde_json::from_str::<Value>(data) else {
                return;
            };
            let Some(id) = value["id"].as_str() else {
                return;
            };
            if kind == "run-exited" {
                pending.retain(|p| {
                    if p.root == root && p.run.as_deref() == Some(id) {
                        host::cancel_schedule(&p.timer);
                        return false;
                    }
                    true
                });
            } else {
                for p in pending.iter_mut() {
                    if p.root == root && p.run.is_none() && value["config"] == p.config {
                        p.run = Some(id.into());
                    }
                }
            }
        }
        "run-output" => {
            let Ok(output) = serde_json::from_str::<RunOutputEvent>(data) else {
                return;
            };
            // 一个运行编号只对应一个开发者工具，不消费其他独立运行的输出。
            let Some(i) = pending
                .iter()
                .position(|p| p.root == root && p.run.as_ref() == Some(&output.run_id))
            else {
                return;
            };
            let tail = &mut pending[i].tail;
            tail.push_str(&output.text);
            if !compilation_finished(tail) {
                trim_tail(tail);
                return;
            }
            let request = pending.remove(i);
            host::cancel_schedule(&request.timer);
            let path = format!("{}/{}", root.trim_end_matches(['/', '\\']), request.dir);
            if request
                .tool
                .has_output(project, &request.dir)
                .unwrap_or(false)
            {
                let _ = plugin.open_tool(project, request.tool, &path);
            } else {
                let title = format!("{}产物目录不完整", request.tool.target_name());
                host::notify(
                    NotificationLevel::Warning,
                    &title,
                    &format!("请检查 {path} 或手动导入脚本生成的目录。"),
                );
            }
        }
        _ => {}
    }
}
