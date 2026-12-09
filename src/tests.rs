use super::*;
use openidea_plugin::{
    language_features::{Document, LanguageFeatures},
    mock::MockHost,
};

/// HBuilderX 根布局可以安装业务 npm 依赖，每个目标仍使用 HBuilderX。
#[test]
fn hbuilder_and_plain_vue() {
    let mock = MockHost::install();
    mock.add_file("App.vue", "");
    mock.add_file("package.json", r#"{"dependencies":{"vue":"3"}}"#);
    assert!(UniApp::default().configurations("/project").is_empty());
    for f in ["pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    let configs = UniApp::default().configurations("/project");
    assert_eq!(configs.len(), 6);
    for c in configs {
        assert_eq!(c.program, "hbuilderx-cli");
        assert!(c.args.contains(&"/project".to_string()));
    }
}

/// 覆盖 Vue 2/3、锁文件、显式包管理器、缺脚本和带空格中文路径。
#[test]
fn cli_matrix() {
    let root = "E:/中文 工程";
    let mock = MockHost::install();
    mock.set_project_root(Some(root));
    for f in ["src/pages.json", "src/manifest.json", "pnpm-lock.yaml"] {
        mock.add_file(f, "{}");
    }
    for (script, pm, expected) in [
        ("build:app", Some("yarn@4"), "yarn"),
        ("build:app-plus", None, "pnpm"),
        ("build:app", Some("npm@10"), "npm"),
    ] {
        let mut scripts =
            json!({"dev:h5":"uni","dev:mp-weixin":"uni","build:h5":"uni","build:mp-weixin":"uni"});
        scripts[script] = json!("uni");
        mock.add_file(
            "package.json",
            &json!({"scripts":scripts,"packageManager":pm}).to_string(),
        );
        let cfg = UniApp::default().configurations(root);
        assert_eq!(cfg.len(), 6);
        assert_eq!(cfg[2].program, "hbuilderx-cli");
        assert_eq!(cfg[2].args.last().unwrap(), root);
        for (i, s) in [
            (0, "dev:h5"),
            (1, "dev:mp-weixin"),
            (3, "build:h5"),
            (4, "build:mp-weixin"),
            (5, script),
        ] {
            assert_eq!(cfg[i].program, expected);
            assert_eq!(cfg[i].args, ["run", s]);
        }
    }
    mock.add_file("package.json", "{}");
    let p = host::project_of(root).unwrap();
    assert!(
        Layout::detect(&p)
            .unwrap()
            .command("uni-web", root)
            .unwrap_err()
            .to_string()
            .contains("dev:h5")
    );
}

/// 设备数据含时间戳；空列表和未知格式必须阻止启动，单设备固定传 udid。
#[test]
fn device_selection() {
    let _mock = MockHost::install();
    assert!(android_device("12:01 {\"success\":true,\"devices\":[]}").is_err());
    assert!(android_device("invalid").is_err());
    assert_eq!(
        android_device(
            r#"12:01 {"success":true,"devices":[{"name":"Pixel","udid":"emulator-5554"}]}"#
        )
        .unwrap(),
        "emulator-5554"
    );
}

/// 核对条件注释、UTF-16 位置、分包 nvue 和不可越界的页面链接。
#[test]
fn page_navigation() {
    let mock = MockHost::install();
    for p in [
        "src/manifest.json",
        "src/pages/a.vue",
        "src/pkg/detail.nvue",
    ] {
        mock.add_file(p, "");
    }
    let text = "{ // #ifdef H5\n \"pages\": [{\"标题\":\"😀\",\"path\":\"pages/a\"},{\"path\":\"../secret\"}],\n // #endif\n \"subPackages\":[{\"pages\":[{\"path\":\"detail\"}],\"root\":\"pkg\"}],}";
    let doc = Document {
        path: "/project/src/pages.json".into(),
        language: "json".into(),
        version: 1,
        text: text.into(),
    };
    let links = UniApp::default().document_links(&doc);
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].target, "src/pages/a.vue");
    let line = text.lines().nth(1).unwrap();
    assert_eq!(
        links[0].range.start.character,
        line[..line.find("pages/a").unwrap()].encode_utf16().count() as u32
    );
    assert_eq!(links[1].target, "src/pkg/detail.nvue");
}

/// 验证 Run 启动前的真实命令入口：先导入工程，设备选择取消时不返回可执行命令。
#[test]
fn prepare_android_and_cancel() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-cli"]);
    for f in ["pages.json", "manifest.json", "App.vue"] {
        mock.add_file(f, "{}");
    }
    mock.on_process("hbuilderx-cli",|args,_| {
        let stdout = if args[0]=="devices" {
            r#"12:01 {"success":true,"devices":[{"name":"One","udid":"A"},{"name":"Two","udid":"B"}]}"#
        } else {"项目导入成功"};
        Ok(openidea_plugin::ProcessOutput{status:Some(0),stdout:stdout.into(),stderr:String::new()})
    });
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-android"}"#;
    mock.answer_next_prompt(Some(&["B"]));
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-cli".into()],
    };
    let result = plugin
        .run_command("prepare", &mock.invocation(), Some(snap))
        .unwrap()
        .unwrap();
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(
        result["args"],
        json!([
            "launch",
            "app-android",
            "--project",
            "/project",
            "--deviceId",
            "B"
        ])
    );
    assert_eq!(
        mock.process_runs()[0].args,
        ["project", "open", "--path", "/project"]
    );
    mock.answer_next_prompt(None);
    assert_eq!(
        plugin.run_command("prepare", &mock.invocation(), Some(snap)),
        Err(Error::Cancelled)
    );
}

/// 缺依赖和缺脚本都应在宿主启动 npm 之前得到可操作的提示。
#[test]
fn cli_preflight_errors() {
    let mock = MockHost::install();
    for f in ["src/pages.json", "src/manifest.json"] {
        mock.add_file(f, "{}");
    }
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-web"}"#;
    let mut plugin = UniApp {
        grants: vec!["process:npm".into()],
    };
    let mut run = || plugin.run_command("prepare", &mock.invocation(), Some(snap));
    mock.add_file("package.json", "{}");
    assert!(run().unwrap_err().to_string().contains("dev:h5"));
    mock.add_file("package.json", r#"{"scripts":{"dev:h5":"uni"}}"#);
    assert!(run().unwrap_err().to_string().contains("npm install"));
    mock.add_file("node_modules", "");
    let patch: Value = serde_json::from_str(&run().unwrap().unwrap()).unwrap();
    assert_eq!(patch["args"], json!(["run", "dev:h5"]));
}

/// 首次点击运行只提示当前包管理器，按钮能打开宿主授权页；授权后不再打扰。
#[test]
fn first_run_permission_flow() {
    let mock = MockHost::install();
    for f in [
        "src/pages.json",
        "src/manifest.json",
        "pnpm-lock.yaml",
        "node_modules",
    ] {
        mock.add_file(f, "");
    }
    mock.add_file("package.json", r#"{"scripts":{"dev:h5":"uni"}}"#);
    let mut plugin = UniApp::default();
    let ctx = mock.invocation();
    let snap = Some(r#"{"id":"plugin:lixuekang.uniapp:uni-web"}"#);
    assert!(plugin.run_command("prepare", &ctx, snap).is_err());
    let notices = mock.notifications_with_actions();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].notification.body.contains("pnpm.cmd"));
    assert!(!notices[0].notification.body.contains("HBuilderX"));
    plugin
        .run_command(&notices[0].actions[0].command, &ctx, None)
        .unwrap();
    assert_eq!(mock.opened_permissions(), 1);
    plugin
        .activate(&Context {
            capabilities: vec!["process:pnpm".into()],
            ..Default::default()
        })
        .unwrap();
    assert!(plugin.run_command("prepare", &ctx, snap).is_ok());
    assert_eq!(mock.notifications_with_actions().len(), 1);
}

/// 独立页面可从菜单直达，保存的值必须实际改变对应工具的启动参数。
#[test]
fn settings_page_controls_runtime() {
    let mock = MockHost::install();
    let mut plugin = UniApp::default();
    plugin
        .run_command("setup", &mock.invocation(), None)
        .unwrap();
    assert_eq!(mock.opened_settings(), [Some("runtime".into())]);
    for f in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    let project = host::project_of("/project").unwrap();
    mock.set_setting("webBrowser", r#""Edge""#);
    let layout = Layout::detect(&project).unwrap();
    assert!(
        layout
            .command("uni-web", "/project")
            .unwrap()
            .1
            .ends_with(&["--browser".into(), "Edge".into()])
    );
    assert!(
        !layout
            .command("uni-build-web", "/project")
            .unwrap()
            .1
            .contains(&"--browser".into())
    );
    mock.add_file(
        "package.json",
        r#"{"packageManager":"pnpm@10","scripts":{"dev:h5":"uni"}}"#,
    );
    mock.set_setting("packageManager", r#""npm""#);
    assert_eq!(
        Layout::detect(&project)
            .unwrap()
            .command("uni-web", "/project")
            .unwrap(),
        ("npm".into(), vec!["run".into(), "dev:h5".into()])
    );
    let devices = r#"{"success":true,"devices":[{"udid":"A"},{"udid":"B"}]}"#;
    mock.set_setting("androidDevice", r#""B""#);
    assert_eq!(android_device(devices).unwrap(), "B");
    mock.set_setting("androidDevice", r#""missing""#);
    assert!(
        android_device(devices)
            .unwrap_err()
            .to_string()
            .contains("未连接")
    );
}

/// 用实际视图消息入口验证项目识别、未绑定、成功、授权跳转和错误回执。
#[test]
fn environment_dialog_reports_in_place() {
    use openidea_plugin::views::{ViewEvent, Views};
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-cli"]);
    for path in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(path, "{}");
    }
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-cli".into()],
    };
    let mut request = |op: &str, tool: &str| -> Value {
        let payload = json!({"op":op, "tool":tool, "seq":7}).to_string();
        plugin
            .handle(
                "environment",
                ViewEvent::Message(payload),
                &mock.invocation(),
            )
            .unwrap();
        let reply: Value = serde_json::from_str(&mock.view_messages().last().unwrap().1).unwrap();
        assert_eq!(reply["seq"], 7);
        reply
    };
    assert_eq!(request("load", "")["tools"][0]["id"], "hbuilderx-cli");
    mock.on_process("hbuilderx-cli", |_, _| {
        Err(Error::Failed(
            "hbuilderx-cli was not found on PATH when this permission was allowed".into(),
        ))
    });
    assert!(
        request("check", "hbuilderx-cli")["message"]
            .as_str()
            .unwrap()
            .contains("cli.exe")
    );
    assert_eq!(mock.opened_permissions(), 0);
    assert!(
        request("choose", "hbuilderx-cli")["message"]
            .as_str()
            .unwrap()
            .contains("授权页")
    );
    assert_eq!(mock.opened_permissions(), 1);
    mock.on_process("hbuilderx-cli", |args, _| {
        assert_eq!(args, ["--help"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    });
    assert!(
        request("check", "hbuilderx-cli")["message"]
            .as_str()
            .unwrap()
            .contains("可以使用")
    );
    assert!(
        request("choose", "unrelated")["message"]
            .as_str()
            .unwrap()
            .contains("请选择")
    );
    assert_eq!(mock.opened_permissions(), 1);
    for path in ["src/pages.json", "src/manifest.json", "pnpm-lock.yaml"] {
        mock.add_file(path, "");
    }
    assert_eq!(request("load", "")["tools"][0]["id"], "pnpm");
    assert!(
        request("check", "pnpm")["message"]
            .as_str()
            .unwrap()
            .contains("pnpm.cmd")
    );
}

/// 页内检查从设置按钮的实际命令进入，分别验证缺少路径、成功、选定其他工具和授权入口。
#[test]
fn runtime_settings_actions_return_inline_diagnostics() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "process:hbuilderx-cli",
        "process:npm",
    ]);
    for path in ["App.vue", "manifest.json", "pages.json"] {
        mock.add_file(path, "{}");
    }
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-cli".into(), "process:npm".into()],
    };
    let ctx = mock.invocation();
    let mut action = |id| match plugin.run_command(id, &ctx, None) {
        Err(Error::Invalid(message)) => message,
        other => panic!("设置按钮没有返回页内校验信息：{other:?}"),
    };
    mock.on_process("hbuilderx-cli", |_, _| {
        Err(Error::Failed(
            "was not found on PATH when this permission was allowed".into(),
        ))
    });
    assert!(action("runtime-report").contains("需要配置：HBuilderX"));
    assert_eq!(mock.opened_permissions(), 0);
    mock.on_process("hbuilderx-cli", |args, _| {
        assert_eq!(args, ["--help"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    });
    assert!(action("runtime-report").contains("检查通过：HBuilderX"));
    for path in ["src/pages.json", "src/manifest.json"] {
        mock.add_file(path, "{}");
    }
    mock.on_process("npm", |args, _| {
        assert_eq!(args, ["--version"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "10".into(),
            stderr: String::new(),
        })
    });
    assert!(action("runtime-report").contains("检查通过：npm"));
    mock.set_setting("runtimeTool", r#""wechat-cli""#);
    assert!(action("runtime-report").contains("cli.bat"));
    assert!(action("runtime-bind").contains("process:wechat-cli"));
    assert_eq!(mock.opened_permissions(), 1);
    mock.set_setting("runtimeTool", r#""other""#);
    assert!(action("runtime-report").contains("无法识别工具"));
    assert!(mock.notifications().is_empty() && mock.revealed_views().is_empty());
}
