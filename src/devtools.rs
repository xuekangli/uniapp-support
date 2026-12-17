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
    warned: bool,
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

/// 运行日志中的编译完成匹配结果。
enum Completion {
    /// 匹配到当前平台或单平台的编译完成行。
    Done,
    /// 出现了完成行但缺少平台标记，无法判断属于哪一端。
    Unmarked,
    /// 尚未出现编译完成行。
    Waiting,
}

/// 单行输出匹配编译完成提示；双端运行时按平台标记区分各自的完成行。
fn completion(text: &str, marker: Option<&str>) -> Completion {
    let mut unmarked = false;
    for line in text.split(['\r', '\n']) {
        let done = (line.contains("Build complete.")
            && (line.contains("DONE") || line.contains("Watching for changes")))
            || line.contains("编译完成。正在监听")
            || line.contains("编译成功。正在监听");
        if !done {
            continue;
        }
        match marker {
            None => return Completion::Done,
            Some(marker) if line.contains(marker) => return Completion::Done,
            Some(_) if line.contains("mp-weixin") || line.contains("mp-alipay") => {}
            Some(_) => unmarked = true,
        }
    }
    if unmarked {
        Completion::Unmarked
    } else {
        Completion::Waiting
    }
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
    /// 按平台独立检查自动打开权限；缺少一端权限时其他已授权平台仍可正常自动打开。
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
        let mut ready = Vec::new();
        for (tool, dir, marker) in targets {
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
            if issues.is_empty() {
                ready.push((*tool, dir.clone(), *marker));
            } else {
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
            }
        }
        if ready.is_empty() {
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
        for (tool, dir, marker) in ready {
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
                    root: root.clone(),
                    config: config.into(),
                    dir,
                    tool,
                    marker,
                    run: None,
                    tail: String::new(),
                    warned: false,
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
        }
        if self.devtools.is_empty() {
            unsubscribe();
        }
        Ok(())
    }
}

/// 计时器到期仍未匹配到完成信号时回收等待项并提示手动导入位置。
pub(super) fn expire(pending: &mut Vec<Pending>, timer: &str, root: Option<&str>) {
    let mut expired = Vec::new();
    pending.retain(|p| {
        if p.timer == timer {
            expired.push((p.tool, p.dir.clone(), p.root.clone()));
            false
        } else {
            true
        }
    });
    for (tool, dir, pending_root) in expired {
        let base = root.unwrap_or(&pending_root).trim_end_matches(['/', '\\']);
        let path = if base.is_empty() {
            dir
        } else {
            format!("{base}/{dir}")
        };
        let name = tool.target_name();
        host::notify(
            NotificationLevel::Warning,
            &format!("{name}自动打开超时"),
            &format!(
                "未识别到{name}编译完成信号。请在编译完成后按 Run 日志手动导入 {path}，或通过工具菜单手动打开产物。"
            ),
        );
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
            let mut i = 0;
            while i < pending.len() {
                let p = &mut pending[i];
                if p.root != root || p.run.as_ref() != Some(&output.run_id) {
                    i += 1;
                    continue;
                }
                p.tail.push_str(&output.text);
                match completion(&p.tail, p.marker) {
                    Completion::Done => {}
                    state => {
                        if matches!(state, Completion::Unmarked) && !p.warned {
                            p.warned = true;
                            let path = format!("{}/{}", root.trim_end_matches(['/', '\\']), p.dir);
                            let name = p.tool.target_name();
                            host::notify(
                                NotificationLevel::Warning,
                                &format!("{name}无法识别平台完成信号"),
                                &format!(
                                    "输出中缺少 mp-weixin 等平台标记。如已完成编译，请按 Run 日志手动导入 {path}，或继续等待带平台标记的完成行。"
                                ),
                            );
                        }
                        trim_tail(&mut p.tail);
                        i += 1;
                        continue;
                    }
                }
                let request = pending.remove(i);
                host::cancel_schedule(&request.timer);
                let path = format!("{}/{}", root.trim_end_matches(['/', '\\']), request.dir);
                if request
                    .tool
                    .has_output(project, &request.dir)
                    .unwrap_or(false)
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
