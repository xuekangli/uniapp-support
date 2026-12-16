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
    marker: Option<&'static str>,
    run: Option<String>,
    tail: String,
    pub(super) timer: String,
}


impl Tool {
    pub(super) fn target_name(self) -> &'static str {
        match self {
            Self::Weixin => "微信小程序",
            Self::Alipay => "支付宝小程序",
        }
    }

    fn required_files(self) -> &'static [&'static str] {
        match self {
            Self::Weixin => &["app.json", "project.config.json"],
            Self::Alipay => &["app.json", "mini.project.json"],
        }
    }
}

/// 工作目录中传给开发者工具的路径统一转换为 file:// URL。
pub(super) fn path_uri(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let mut out = String::from(if normalized.starts_with('/') { "file://" } else { "file:///" });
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

/// 启动开发者工具。支付宝开发者工具的启动文件保持在终端中运行，关闭工具后自动结束。
pub(super) fn open(tool: Tool, path: &str) -> Result<(), Error> {
    match tool {
        Tool::Weixin => host::open_terminal(
            "微信开发者工具",
            "wechat-cli",
            &["open".into(), "--project".into(), path.into()],
        )
        .map_err(|e| setup::permission_tip(format!("请为 wechat-cli 选择微信开发者工具目录的 cli.bat（macOS 为 cli），或手动导入 {path}。{e}"))),
        Tool::Alipay => host::open_terminal(
            "支付宝开发者工具",
            "alipay-cli",
            &[
                "--".into(),
                "--windowMode".into(),
                "lite".into(),
                "--projectUri".into(),
                path_uri(path),
                "--volDriverChannelName".into(),
                "HBuilderX".into(),
                "--volDriverLaunchMode".into(),
                "launchOnly".into(),
            ],
        )
        .map_err(|e| setup::permission_tip(format!("请为 alipay-cli 选择支付宝小程序开发者工具的启动文件（macOS 选应用内 Contents/MacOS/小程序开发者工具），或手动导入 {path}。{e}"))),
    }
}

/// 单行输出匹配编译完成提示；双端运行时按平台产物路径区分各自的完成行。
fn ready(text: &str, marker: Option<&str>) -> bool {
    text.split(['\r', '\n']).any(|line| {
        let done = (line.contains("Build complete.")
            && (line.contains("DONE") || line.contains("Watching for changes")))
            || line.contains("编译完成。正在监听")
            || line.contains("编译成功。正在监听");
        done && marker.map_or(true, |m| line.contains(m))
    })
}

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
    /// 订阅运行日志并在首次编译成功后打开对应开发者工具。缺少自动打开配置时仅提示，不影响编译。
    pub(super) fn wait_for_tools(
        &mut self,
        project: &Project,
        snap: &Value,
        targets: &[(Tool, String, Option<&'static str>)],
    ) -> Result<(), Error> {
        let root = project.root()?;
        let config = crate::detector_id(snap)
            .or_else(|| snap["id"].as_str())
            .unwrap_or_default();
        let mut issues = Vec::new();
        let mut tools = Vec::new();
        for (tool, _, _) in targets {
            if tools.contains(tool) {
                continue;
            }
            tools.push(*tool);
            if !self.grants.iter().any(|g| g == "run.output")
                && !issues.iter().any(|s: &String| s.contains("run.output"))
            {
                issues.push("请勾选 run.output，允许识别首次编译成功的提示。".to_owned());
            }
            let issue = match tool {
                Tool::Weixin => self.wechat_cli_issue(project),
                Tool::Alipay => self.alipay_cli_issue(),
            };
            if let Some(issue) = issue {
                issues.push(issue);
            }
        }
        if !issues.is_empty() {
            let title = if tools.len() == 1 {
                format!("{}将继续编译，暂不自动打开", tools[0].target_name())
            } else {
                "小程序将继续编译，暂不自动打开".to_owned()
            };
            let paths = targets
                .iter()
                .map(|(_, dir, _)| format!("{root}/{dir}"))
                .collect::<Vec<_>>()
                .join("、");
            let _ = host::notify_with_actions(
                NotificationLevel::Warning,
                &title,
                &format!("{}\n配置后重新运行，或手动导入 {paths}。", issues.join("\n")),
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
        let start = self.devtools.len();
        for (tool, dir, marker) in targets {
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
            let Some(timer) = ready_timer else {
                for pending in self.devtools.drain(start..) {
                    host::cancel_schedule(&pending.timer);
                }
                if self.devtools.is_empty() {
                    unsubscribe();
                }
                host::notify(
                    NotificationLevel::Warning,
                    "未启用开发者工具自动打开",
                    "请在首次编译后通过工具菜单手动打开开发者工具。",
                );
                return Ok(());
            };
            self.devtools.push(Pending {
                root: root.clone(),
                config: config.into(),
                dir: dir.clone(),
                tool: *tool,
                marker: *marker,
                run: None,
                tail: String::new(),
                timer,
            });
        }
        Ok(())
    }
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
pub(super) fn handle(pending: &mut Vec<Pending>, event: &Event, project: &Project, root: &str) {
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
                    if p.root == root
                        && p.run.is_none()
                        && value["config"] == p.config
                    {
                        p.run = Some(id.into());
                    }
                }
            }
        }
        "run-output" => {
            let Ok(output) = serde_json::from_str::<RunOutputEvent>(data) else {
                return;
            };
            let mut i = 0;
            while i < pending.len() {
                let p = &mut pending[i];
                if p.root != root || p.run.as_ref() != Some(&output.run_id) {
                    i += 1;
                    continue;
                }
                p.tail.push_str(&output.text);
                if !ready(&p.tail, p.marker) {
                    trim_tail(&mut p.tail);
                    i += 1;
                    continue;
                }
                let request = pending.remove(i);
                host::cancel_schedule(&request.timer);
                let path = format!("{}/{dir}", root.trim_end_matches(['/', '\\']), dir = request.dir);
                let required = request.tool.required_files();
                if required
                    .iter()
                    .all(|f| project.exists(&format!("{}/{f}", request.dir)).unwrap_or(false))
                {
                    let _ = open(request.tool, &path);
                } else {
                    let title = format!("{}产物目录不完整", request.tool.target_name());
                    host::notify(
                        NotificationLevel::Warning,
                        &title,
                        &format!("请检查 {path} 或手动导入脚本生成的目录。"),
                    );
                }
            }
        }
        _ => {}
    }
}
