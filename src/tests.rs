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
    assert!(UniApp.configurations("/project").is_empty());
    for f in ["pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    let configs = UniApp.configurations("/project");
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
        let cfg = UniApp.configurations(root);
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
    let links = UniApp.document_links(&doc);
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
    let result = UniApp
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
        UniApp.run_command("prepare", &mock.invocation(), Some(snap)),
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
    let run = || UniApp.run_command("prepare", &mock.invocation(), Some(snap));
    mock.add_file("package.json", "{}");
    assert!(run().unwrap_err().to_string().contains("dev:h5"));
    mock.add_file("package.json", r#"{"scripts":{"dev:h5":"uni"}}"#);
    assert!(run().unwrap_err().to_string().contains("npm install"));
    mock.add_file("node_modules", "");
    let patch: Value = serde_json::from_str(&run().unwrap().unwrap()).unwrap();
    assert_eq!(patch["args"], json!(["run", "dev:h5"]));
}
