//! 只在本插件发起的微信运行首次编译成功后打开开发者工具。
use crate::{UniApp, setup};
use openidea_plugin::{
    Error, Event, EventKind, NotificationAction, NotificationLevel, Project, RunOutputEvent, host,
};
use serde_json::Value;

/// 工作区和配置共同定位待启动项；宿主分配运行编号后只接受对应进程的消息。
pub(super) struct Pending {
    root: String,
    config: String,
    dir: String,
    run: Option<String>,
    tail: String,
    pub(super) timer: String,
}

/// 从已批准的微信 CLI 启动。交给终端处理登录、服务端口提示，不阻塞编译器。
pub(super) fn open(path: &str) -> Result<(), Error> {
    host::open_terminal("微信开发者工具", "wechat-cli", &["open".into(), "--project".into(), path.into()])
        .map_err(|e| setup::permission_tip(format!("请为 wechat-cli 选择微信开发者工具目录的 cli.bat（macOS 为 cli），或手动导入 {path}。{e}")))
}

impl UniApp {
    /// 订阅权限可选，未授权时不影响编译和监听，工具菜单仍能手动打开产物。
    pub(super) fn wait_for_wechat(
        &mut self,
        project: &Project,
        snap: &Value,
        dir: &str,
    ) -> Result<(), Error> {
        let root = project.root()?;
        let config = crate::detector_id(snap)
            .or_else(|| snap["id"].as_str())
            .unwrap_or_default();
        // 编译器独立工作，只有自动打开依赖这两项。缺项时直接给出修复入口和手动导入路径。
        let mut issues = Vec::new();
        if !self.grants.iter().any(|g| g == "run.output") {
            issues.push("请勾选 run.output，允许识别首次编译成功的提示。".to_owned());
        }
        if let Some(issue) = self.wechat_cli_issue(project) {
            issues.push(issue);
        }
        if !issues.is_empty() {
            let _ = host::notify_with_actions(
                NotificationLevel::Warning,
                "微信小程序将继续编译，暂不自动打开",
                &format!(
                    "{}\n配置后重新运行，或手动导入 {root}/{dir}。",
                    issues.join("\n")
                ),
                &[
                    NotificationAction::new("前往工具授权", "permissions"),
                    NotificationAction::new("运行环境", "setup"),
                ],
            );
            return Ok(());
        }

        // 同一配置如果上次启动被取消，覆盖尚无运行编号的旧请求。
        self.wechat.retain(|p| {
            if p.root == root && p.config == config && p.run.is_none() {
                host::cancel_schedule(&p.timer);
                return false;
            }
            true
        });
        // 宿主最多允许同时存在 16 个计时器。prepare 后未能启动或迟迟没有成功输出时回收订阅。
        let timer = (0..16)
            .map(|i| format!("uni-weixin-{i}"))
            .find(|key| !self.wechat.iter().any(|p| &p.timer == key));
        let ready = timer.filter(|key| {
            !config.is_empty()
                && (!self.wechat.is_empty()
                    || (host::subscribe(EventKind::RunStarted).is_ok()
                        && host::subscribe(EventKind::RunExited).is_ok()
                        && host::subscribe(EventKind::RunOutput).is_ok()))
                && host::schedule(key, 300_000).is_ok()
        });
        let Some(timer) = ready else {
            if self.wechat.is_empty() {
                unsubscribe();
            }
            host::notify(
                NotificationLevel::Warning,
                "未启用微信自动打开",
                "请在首次编译后通过工具菜单打开微信开发者工具。",
            );
            return Ok(());
        };
        self.wechat.push(Pending {
            root,
            config: config.into(),
            dir: dir.into(),
            run: None,
            tail: String::new(),
            timer,
        });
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
            } else if let Some(p) = pending
                .iter_mut()
                .find(|p| p.root == root && p.run.is_none() && value["config"] == p.config)
            {
                p.run = Some(id.into());
            }
        }
        "run-output" => {
            let Ok(output) = serde_json::from_str::<RunOutputEvent>(data) else {
                return;
            };
            let Some(i) = pending
                .iter()
                .position(|p| p.root == root && p.run.as_ref() == Some(&output.run_id))
            else {
                return;
            };
            let p = &mut pending[i];
            // 宿主可能在任意位置分块，只保留当前行的一小段用于跨块匹配。
            p.tail.push_str(&output.text);
            let ready = (p.tail.contains("Build complete.")
                && (p.tail.contains("DONE") || p.tail.contains("Watching for changes")))
                || p.tail.contains("编译完成。正在监听")
                || p.tail.contains("编译成功。正在监听");
            if !ready {
                let line = p.tail.rsplit(['\r', '\n']).next().unwrap_or("");
                p.tail = line
                    .chars()
                    .skip(line.chars().count().saturating_sub(48))
                    .collect();
                return;
            }
            let request = pending.remove(i);
            host::cancel_schedule(&request.timer);
            let dir = request.dir;
            let path = format!("{}/{dir}", root.trim_end_matches(['/', '\\']));
            if ["app.json", "project.config.json"]
                .iter()
                .all(|f| project.exists(&format!("{dir}/{f}")).unwrap_or(false))
            {
                let _ = open(&path);
            } else {
                host::notify(
                    NotificationLevel::Warning,
                    "微信产物目录不完整",
                    &format!("请检查 {path} 或手动导入脚本生成的目录。"),
                );
            }
        }
        _ => {}
    }
}
