use super::*;
use openidea_plugin::{
    language_features::{Document, LanguageFeatures},
    mock::MockHost,
};

/// 通过公开 provider 验证模板和脚本双向排序、两种工程布局及 UTF-16 坐标。仅使用编辑器内存中的文档。
#[test]
fn event_definitions_without_vue_tooling() {
    use openidea_plugin::{Position, Range, providers::Providers};
    let template = "<template>\r\n<!-- 条件编译 -->\r\n<view title='中文😀' @click=\"NavChange\"\r\n  @tap.stop = ' NavChange(row) ' v-on:order-finished.once=\"NavChange($event)\" />\r\n</template>";
    let script = "<script>const unrelated = { methods: { NavChange() {} } };\r\nexport default { data() { return { NavChange: 1 } }, methods: { /*😀*/ async NavChange(e) {} } };\r\n</script>";
    for (layout, source) in [
        ("", format!("{template}\r\n{script}")),
        ("src/", format!("{script}\r\n{template}")),
    ] {
        let mock = MockHost::install();
        mock.add_file(&format!("{layout}pages.json"), "{}");
        mock.add_file(&format!("{layout}manifest.json"), "{}");
        let doc = Document {
            path: format!("/project/{layout}pages/index.vue"),
            language: "vue".into(),
            version: 3,
            text: source,
        };
        let (line, decl) = doc
            .text
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("async NavChange"))
            .unwrap();
        let start = decl[..decl.find("NavChange(e)").unwrap()]
            .encode_utf16()
            .count() as u32;
        let target = Range::new(
            Position::new(line as u32, start),
            Position::new(line as u32, start + 9),
        );
        let mut clicks = 0;
        for (line, attr) in doc
            .text
            .lines()
            .enumerate()
            .filter(|(_, l)| l.contains("@click") || l.contains("@tap"))
        {
            for (idx, _) in attr.match_indices("NavChange") {
                let col = attr[..idx].encode_utf16().count() as u32 + 3;
                let found = UniApp::default().definition(&doc, Position::new(line as u32, col));
                assert_eq!(
                    found,
                    [openidea_plugin::Location {
                        path: doc.path.clone(),
                        range: target
                    }],
                    "{attr}"
                );
                clicks += 1;
            }
        }
        assert_eq!(clicks, 3);
    }
}

/// 覆盖真正的方法属性和误跳场景，包括同名局部变量、注释、普通属性、成员调用和调用参数。
#[test]
fn event_definitions_respect_template_and_method_scope() {
    use openidea_plugin::{Position, providers::Providers};
    let mock = MockHost::install();
    let cases = [
        ("<button @custom='|save'/>", true),
        ("<button v-on:submit.prevent='|save(row)'/>", true),
        ("<button @tap='|other'/>", true),
        ("<button @tap='model.|save(row)'/>", false),
        ("<button title='|save'/>", false),
        ("<button @tap='save(|other)'/>", true),
        ("<button @tap='|missing'/>", false),
        ("<button @tap='|computedOnly'/>", true),
        ("<button @tap='|save + other'/>", true),
        ("<!-- <button @tap='|save'/> -->", false),
        ("<view v-pre><button @tap='|save'/></view>", false),
        (
            "<view v-for='save in items'><button @tap='|save'/></view>",
            true,
        ),
        (
            "<template #item='{save}'><button @tap='|save'/></template>",
            true,
        ),
        (
            "<view v-for='row in items'><button @tap='|save(row)'/></view>",
            true,
        ),
    ];
    let script = "<script lang='ts'>export default defineComponent({computed:{computedOnly(){}},methods:{save: function(row: unknown){},other: () => {}}})</script>";
    for (i, (html, expected)) in cases.into_iter().enumerate() {
        let source = format!("<template>{html}</template>{script}");
        let at = Position::new(
            0,
            source[..source.find('|').unwrap()].encode_utf16().count() as u32,
        );
        let doc = Document {
            path: "/project/Index.vue".into(),
            language: "vue".into(),
            version: 1,
            text: source.replace('|', ""),
        };
        if i == 0 {
            assert!(
                UniApp::default().definition(&doc, at).is_empty(),
                "普通 Vue 工程"
            );
            mock.add_file("pages.json", "{}");
            mock.add_file("manifest.json", "{}");
        }
        assert_eq!(
            !UniApp::default().definition(&doc, at).is_empty(),
            expected,
            "{html}"
        );
    }
}

/// 通过真实的 provider 入口核对开始/结束标签、Vue 注册别名和两种工程布局，项目中没有 JS 配置和类型包。
#[test]
fn component_tags_open_the_imported_file() {
    use openidea_plugin::{Position, providers::Providers};
    let mock = MockHost::install();
    let root = "E:/中文 工程";
    mock.set_project_root(Some(root));
    for dir in ["", "src/", "ColorUI-UniApp/", "apps/商城 A/src/"] {
        for path in [
            "pages.json",
            "manifest.json",
            "pages/home/index.vue",
            "shared/MyPanel.nvue",
        ] {
            mock.add_file(&format!("{dir}{path}"), "{}");
        }
        let script = "<script>import page from '@/pages/home/index.vue'; import MyPanel from '../shared/MyPanel.nvue'; export default {components:{'ptms-home':page,MyPanel}}</script>";
        for (markup, file) in [
            ("<pt|ms-home />", "pages/home/index.vue"),
            ("<ptms-home></ptms-|home>", "pages/home/index.vue"),
            ("<my-|panel/>", "shared/MyPanel.nvue"),
            ("<My|Panel/>", "shared/MyPanel.nvue"),
        ] {
            for text in [
                format!("{script}<template>😀{markup}</template>"),
                format!("<template>😀{markup}</template>{script}"),
            ] {
                let at = Position::new(
                    0,
                    text[..text.find('|').unwrap()].encode_utf16().count() as u32,
                );
                let doc = Document {
                    path: format!("{root}/{dir}pages/index.vue").replace('/', "\\"),
                    language: "vue".into(),
                    version: 2,
                    text: text.replace('|', ""),
                };
                let targets = UniApp::default().definition(&doc, at);
                assert_eq!(targets.len(), 1, "{markup} {dir}");
                assert_eq!(targets[0].path, format!("{root}/{dir}{file}"));
            }
        }
    }
}

/// 验证 setup、无需 script 的 easycom、显式注册优先以及无法确定目标时不返回错误路径。
#[test]
fn component_tags_setup_and_easycom() {
    use openidea_plugin::{Position, providers::Providers};
    let mock = MockHost::install();
    for f in [
        "manifest.json",
        "parts/Child.vue",
        "components/my-card/my-card.vue",
        "uni_modules/uni-badge/components/uni-badge/uni-badge.vue",
    ] {
        mock.add_file(f, "{}");
    }
    for (config, markup, script, file) in [
        (
            "{}",
            "<my-|card/>",
            "",
            Some("components/my-card/my-card.vue"),
        ),
        (
            "{}",
            "<uni-|badge/>",
            "",
            Some("uni_modules/uni-badge/components/uni-badge/uni-badge.vue"),
        ),
        (
            "{}",
            "<my-|card/>",
            "<script setup lang='ts'>import MyCard from './parts/Child.vue'</script>",
            Some("parts/Child.vue"),
        ),
        (
            "{}",
            "<my-|card/>",
            "<script>import MyCard from '../../outside.vue';export default {components:{MyCard}}</script>",
            None,
        ),
        (
            "{}",
            "<my-|card/>",
            "<script setup>import MyCard from './missing.vue'</script>",
            None,
        ),
        ("{}", "<p v-pre><my-|card/></p>", "", None),
        ("{}", "<!-- <my-|card/> -->", "", None),
        (r#"{"easycom":{"autoscan":false}}"#, "<my-|card/>", "", None),
        (
            r#"{"easycom":{"custom":{"^my-(.*)":"other/$1.vue"}}}"#,
            "<my-|card/>",
            "",
            None,
        ),
        (
            r#"{"easycom":{"autoscan":false,"custom":{"^custom-(.*)$":"@/parts/$1.vue"}}}"#,
            "<custom-Ch|ild/>",
            "",
            Some("parts/Child.vue"),
        ),
        ("{}", "<vi|ew/>", "", None),
    ] {
        mock.add_file("pages.json", config);
        let text = format!("<template>{markup}</template>{script}");
        let at = Position::new(0, text.find('|').unwrap() as u32);
        let doc = Document {
            path: "/project/App.vue".into(),
            language: "vue".into(),
            version: 1,
            text: text.replace('|', ""),
        };
        let targets = UniApp::default().definition(&doc, at);
        assert_eq!(
            targets.first().map(|l| l.path.clone()),
            file.map(|f| format!("/project/{f}")),
            "{markup}, {script}, {config}"
        );
    }
}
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
    // H5 已由清单注册；同一项目不能再返回同 ID 的临时入口。
    assert_eq!(configs.len(), 5);
    for c in configs {
        assert_ne!(c.id, "uni-web");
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
        assert_eq!(cfg[0].id, "uni-web-script");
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
        Layout::detect(&p, "")
            .unwrap()
            .command("uni-web", &p)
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
    // 相同页面在多个工程中出现时，只允许在当前清单所在目录查找。
    mock.add_file("apps/商城/src/manifest.json", "{}");
    mock.add_file("apps/商城/src/pages/a.vue", "");
    let nested = Document {
        path: "/project/apps/商城/src/pages.json".into(),
        ..doc
    };
    let links = UniApp::default().document_links(&nested);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target, "apps/商城/src/pages/a.vue");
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
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    let mut plugin = UniApp::default();
    plugin
        .run_command("setup", &mock.invocation(), None)
        .unwrap();
    assert_eq!(mock.opened_settings(), [Some("runtime".into())]);
    for f in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    let project = host::project_of("/project").unwrap();
    let ctx = mock.invocation();
    let snap = Some(r#"{"id":"plugin:lixuekang.uniapp:uni-web"}"#);
    plugin.grants.push(format!("process:{H5_NODE}"));
    mock.on_process(H5_NODE, |args, _| {
        assert_eq!(args.last().unwrap(), "check");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "H5 编译器：test".into(),
            stderr: String::new(),
        })
    });
    for (manifest, expected) in [("{}", "2"), ("{ // Vue 3\n \"vueVersion\":3,}", "3")] {
        mock.add_file("manifest.json", manifest);
        let reply = plugin.run_command("prepare", &ctx, snap).unwrap().unwrap();
        let run: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(run["command"], H5_NODE);
        assert_eq!(run["args"][3], expected);
        assert_eq!(run["args"][4], "/project");
        assert_eq!(run["args"].as_array().unwrap().len(), 5);
    }
    mock.add_file("manifest.json", r#"{"vueVersion":"4"}"#);
    assert!(
        plugin
            .run_command("prepare", &ctx, snap)
            .unwrap_err()
            .to_string()
            .contains("vueVersion=4")
    );
    mock.add_file(
        "package.json",
        r#"{"packageManager":"pnpm@10","scripts":{"dev:h5":"uni"}}"#,
    );
    mock.set_setting("packageManager", r#""npm""#);
    assert_eq!(
        Layout::detect(&project, "")
            .unwrap()
            .command("uni-web", &project)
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

/// 模拟首次绑定 Node 后的新实例，不调用动态配置枚举，直接启动原有工具栏入口。
#[test]
fn h5_after_grant_uses_static_entry_without_discovery() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    let ctx = mock.invocation();
    let mut plugin = UniApp::default();
    let snap = Some(r#"{"id":"plugin:lixuekang.uniapp:uni-web","detected":true}"#);
    assert!(plugin.run_command("prepare", &ctx, snap).is_err());
    plugin
        .activate(&Context {
            capabilities: vec!["process:hbuilderx-node".into()],
            ..Default::default()
        })
        .unwrap();
    mock.on_process(H5_NODE, |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "H5 编译器：test".into(),
            stderr: String::new(),
        })
    });
    // 根布局也可能有 dev:h5；清单入口必须使用其绑定的 Node，项目脚本另有入口。
    mock.add_file("package.json", r#"{"scripts":{"dev:h5":"uni"}}"#);
    let reply = plugin.run_command("prepare", &ctx, snap).unwrap().unwrap();
    let run: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(run["command"], H5_NODE);
    assert_eq!(run["args"][3], "2");
    mock.set_run_configurations(vec![PluginRunConfiguration {
        id: "uni-web".into(),
        program: H5_NODE.into(),
        ..Default::default()
    }]);
    plugin.run_command("run-h5", &ctx, None).unwrap();
    assert_eq!(mock.configuration_runs().len(), 1);
    assert!(mock.saved_run_configs().is_empty());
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
    assert_eq!(request("load", "")["tools"][0]["id"], H5_NODE);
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
        "process:hbuilderx-node",
        "process:npm",
    ]);
    for path in ["App.vue", "manifest.json", "pages.json"] {
        mock.add_file(path, "{}");
    }
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-node".into(), "process:npm".into()],
    };
    let ctx = mock.invocation();
    let mut action = |id| match plugin.run_command(id, &ctx, None) {
        Err(Error::Invalid(message)) => message,
        other => panic!("设置按钮没有返回页内校验信息：{other:?}"),
    };
    mock.on_process(H5_NODE, |_, _| {
        Err(Error::Failed(
            "was not found on PATH when this permission was allowed".into(),
        ))
    });
    assert!(action("runtime-report").contains("需要配置：H5 独立编译器"));
    assert_eq!(mock.opened_permissions(), 0);
    mock.on_process(H5_NODE, |args, _| {
        assert_eq!(args.last().unwrap(), "check");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "H5 编译器：test".into(),
            stderr: String::new(),
        })
    });
    assert!(action("runtime-report").contains("检查通过：H5 独立编译器"));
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

/// 对公开 definition 接口逐项断言文件和 UTF-16 坐标，工程内只有业务源文件。
#[test]
fn vue_navigation_in_unconfigured_project() {
    use openidea_plugin::providers::Providers;
    let mock = MockHost::install();
    let mixin = "export default {methods:{refresh(){}}}";
    let api = "export function loadRows() {return []}";
    let child = "<script setup lang='ts'>const props=defineProps<{ rowCount: number }>();const emit=defineEmits(['save'])</script>";
    for (path, text) in [
        ("pages.json", "{}"),
        ("manifest.json", "{}"),
        ("shared/base.js", mixin),
        ("lib/api.ts", api),
        ("lib/index.ts", "export {loadRows as fetch} from './api'"),
        ("components/Panel.vue", child),
    ] {
        mock.add_file(path, text);
    }
    let options = r#"<script>
import base from '@/shared/base'
import Panel from '@/components/Panel.vue'
export default { components:{Panel}, mixins:[base], props:['title'], inject:['client'],
data(){return {form:{count:1}, rows:[]}},
computed:{total(){return this.form.count}, tabs(){return this.rows.map(row=>({label:row.name}))}},
methods:{save(){ this.refresh() }}}
</script>"#;
    let setup = r#"<script setup lang="ts">
import {fetch as read} from '@/lib'
interface Props { heading: string }
const props=defineProps<Props>()
const rows=ref([])
const state=reactive({count:0})
function save(row: number){return row}
</script>"#;
    let tests = [
        (options, "<view>{{ fo|rm.count }}</view>", "", "form:{"),
        (options, "<view>{{ form.co|unt }}</view>", "", "count:1"),
        (options, "<view :value='to|tal'/>", "", "total()"),
        (options, "<view v-if='ti|tle'/>", "", "'title'"),
        (options, "<view>{{ cli|ent }}</view>", "", "'client'"),
        (
            options,
            "<view @tap='re|fresh'/>",
            "shared/base.js",
            "refresh()",
        ),
        (
            options,
            "<Panel :row-|count='1'/>",
            "components/Panel.vue",
            "rowCount:",
        ),
        (
            options,
            "<Panel @sa|ve='save'/>",
            "components/Panel.vue",
            "'save'",
        ),
        (
            options,
            "<view v-for='(item,i) in rows'>{{ it|em }}</view>",
            "",
            "item,i",
        ),
        (options, "<view v-for='item in ro|ws'/>", "", "rows:[]"),
        (
            options,
            "<template #default='{value: msg}'>{{ ms|g }}</template>",
            "",
            "msg}",
        ),
        (
            options,
            "<view v-for='tab in tabs'>{{ tab.la|bel }}</view>",
            "",
            "label:row",
        ),
        (setup, "<view @tap='sa|ve(1)'/>", "", "save(row"),
        (setup, "<view>{{ props.hea|ding }}</view>", "", "heading:"),
        (setup, "<view>{{ hea|ding }}</view>", "", "heading:"),
        (setup, "<view>{{ state.co|unt }}</view>", "", "count:0"),
        (setup, "<view>{{ ro|ws }}</view>", "", "rows=ref"),
        (setup, "<view @tap='re|ad()'/>", "lib/api.ts", "loadRows()"),
        (setup, "<view :data='rows.map(row => ro|w)'/>", "", "row =>"),
        (setup, "<view class='button act|ive'/>", "", ".active{"),
        (
            setup,
            "<view :class=\"{ 'ac|tive': rows }\"/>",
            "",
            ".active{",
        ),
        (
            setup,
            "<view :class=\"rows ? 'ac|tive' : ''\"/>",
            "",
            ".active{",
        ),
    ];
    for (script, html, file, needle) in tests {
        let marked = format!(
            "<template>😀{html}</template>\r\n{script}\r\n<style scoped>@media screen {{.active{{color:red}}}}</style>"
        );
        let offset = marked.find('|').unwrap();
        let doc = Document {
            path: "/project/pages/home.vue".into(),
            language: "vue".into(),
            version: 1,
            text: marked.replace('|', ""),
        };
        let actual = UniApp::default().definition(&doc, crate::events::position(&doc.text, offset));
        let dest = match file {
            "shared/base.js" => mixin,
            "lib/api.ts" => api,
            "components/Panel.vue" => child,
            _ => &doc.text,
        };
        let at = dest.rfind(needle).unwrap() + usize::from(needle.starts_with('.'));
        assert_eq!(actual.len(), 1, "{html}");
        assert_eq!(
            actual[0].path,
            if file.is_empty() {
                doc.path.clone()
            } else {
                format!("/project/{file}")
            },
            "{html}"
        );
        assert_eq!(
            actual[0].range.start,
            crate::events::position(dest, at),
            "{html}"
        );
    }
    // 脚本引用也走宿主的同一入口，跟踪局部形参、this 和跨文件导入。
    for (script, call, needle, dest) in [
        (options, "this.form.co|unt", "count:1", ""),
        (options, "this.re|fresh", "refresh()", "shared/base.js"),
        (setup, "return ro|w", "row: number", ""),
        (
            "<script setup>import {fetch as read} from '@/lib'; re|ad()</script>",
            "re|ad()",
            "loadRows()",
            "lib/api.ts",
        ),
    ] {
        let source = script.replace('|', "");
        let click = source.find(&call.replace('|', "")).unwrap() + call.find('|').unwrap();
        let doc = Document {
            path: "/project/page.vue".into(),
            language: "vue".into(),
            version: 1,
            text: source,
        };
        let loc = UniApp::default().definition(&doc, crate::events::position(&doc.text, click));
        let target = match dest {
            "shared/base.js" => mixin,
            "lib/api.ts" => api,
            _ => &doc.text,
        };
        assert_eq!(loc.len(), 1, "{call}");
        assert_eq!(
            loc[0].range.start,
            crate::events::position(target, target.find(needle).unwrap()),
            "{call}"
        );
    }
}

/// 脚本文件也使用同一声明提供器；别名后的局部同名对象、循环导出及普通 Vue 工程不能误跳。
#[test]
fn local_module_scope_and_cycles() {
    use openidea_plugin::providers::Providers;
    let mock = MockHost::install();
    mock.add_file("lib/original.ts", "export const answer=42");
    mock.add_file("lib/a.js", "export * from './b'");
    mock.add_file("lib/b.js", "export * from './a'");
    for (marked, expected) in [
        (
            "import { answer as value } from '@/lib/original'; val|ue",
            Some(("lib/original.ts", "answer")),
        ),
        (
            "import * as api from '@/lib/original'; api.an|swer",
            Some(("lib/original.ts", "answer")),
        ),
        (
            "const obj={field:0}; function f(){const obj={field:1}; return obj.fi|eld}",
            Some(("index.ts", "field:1")),
        ),
        (
            "const obj={field:0}; function f(obj){return obj.fi|eld}",
            None,
        ),
        (
            "import {missing} from '@/lib/a'; mis|sing",
            Some(("index.ts", "missing}")),
        ),
        ("const field=1; const sample='fi|eld'", None),
    ] {
        let click = marked.find('|').unwrap();
        let doc = Document {
            path: "/project/index.ts".into(),
            language: "typescript".into(),
            version: 1,
            text: marked.replace('|', ""),
        };
        if marked.contains("as value") {
            assert!(
                UniApp::default()
                    .definition(&doc, crate::events::position(&doc.text, click))
                    .is_empty()
            );
            mock.add_file("pages.json", "{}");
            mock.add_file("manifest.json", "{}");
        }
        let result = UniApp::default().definition(&doc, crate::events::position(&doc.text, click));
        match expected {
            Some((path, needle)) => {
                let source = if path == "index.ts" {
                    doc.text.as_str()
                } else {
                    "export const answer=42"
                };
                assert_eq!(result.len(), 1, "{marked}");
                assert_eq!(result[0].path, format!("/project/{path}"));
                assert_eq!(
                    result[0].range.start,
                    crate::events::position(source, source.find(needle).unwrap()),
                    "{marked}"
                );
            }
            None => assert!(result.is_empty(), "{marked}"),
        }
    }
}

/// 同一份独立 TS 类型既可从父组件的属性名跳转，也可从子组件的嵌套表达式跳转。
#[test]
fn imported_vue_props_without_project_config() {
    use openidea_plugin::providers::Providers;
    let mock = MockHost::install();
    let types = "export interface PanelProps { dataRow: { title: string } }";
    let child = r#"<template>{{ props.dataRow.title }}</template>
<script setup lang="ts">import type { Model } from '@/types';
const props=withDefaults(defineProps<Model>(), {})</script>"#;
    for (file, text) in [
        ("pages.json", "{}"),
        ("manifest.json", "{}"),
        (
            "types/index.ts",
            "export type { PanelProps as Model } from './model'",
        ),
        ("types/model.ts", types),
        ("Panel.vue", child),
    ] {
        mock.add_file(file, text)
    }
    for (file, text, needle, key) in [
        (
            "Page.vue",
            r#"<template><Panel :data-row="row"/></template><script setup>import Panel from './Panel.vue'</script>"#,
            ":data-row",
            "dataRow",
        ),
        ("Panel.vue", child, ".title", "title"),
    ] {
        let doc = Document {
            path: format!("/project/{file}"),
            language: "vue".into(),
            version: 1,
            text: text.into(),
        };
        let loc = UniApp::default().definition(
            &doc,
            crate::events::position(text, text.find(needle).unwrap() + 2),
        );
        assert_eq!(loc.len(), 1, "{needle}");
        assert_eq!(loc[0].path, "/project/types/model.ts");
        assert_eq!(
            loc[0].range.start,
            crate::events::position(types, types.find(key).unwrap())
        );
    }
}
/// 全局名称可与导入名及文件名不同；检查两种工程布局、关闭标签、属性和局部覆盖。
#[test]
fn globally_registered_component_navigation() {
    use openidea_plugin::providers::Providers;
    for (dir, entry, registration) in [
        (
            "",
            "main.js",
            "import Framework from 'vue'; Framework.component('my-banner', Header)",
        ),
        (
            "src/",
            "main.ts",
            "import {createSSRApp as factory} from 'vue'; export function createApp(){const app=factory({}); app.component('MyBanner', Header); return {app}}",
        ),
    ] {
        let mock = MockHost::install();
        let global = "<script>export default {props:{bgColor:String}}</script>";
        for (file, content) in [
            ("pages.json", "{}"),
            ("manifest.json", "{}"),
            ("ui/Bar.vue", global),
            ("Local.vue", ""),
        ] {
            mock.add_file(&format!("{dir}{file}"), content);
        }
        mock.add_file(&format!("{dir}{entry}"),&format!("import Header from './ui/Bar.vue';{registration};function unrelated(Header,app){{app.component('ghost-tag',Header)}}"));
        for (markup, expected, needle) in [
            (
                "<template><my-ba|nner/></template>",
                Some("ui/Bar.vue"),
                None,
            ),
            (
                "<template><my-banner></my-ba|nner></template>",
                Some("ui/Bar.vue"),
                None,
            ),
            (
                "<template><my-banner bgCo|lor='green'/></template>",
                Some("ui/Bar.vue"),
                Some("bgColor"),
            ),
            (
                "<template><my-ba|nner/></template><script setup>import MyBanner from '@/Local.vue'</script>",
                Some("Local.vue"),
                None,
            ),
            ("<template><gho|st-tag/></template>", None, None),
        ] {
            let idx = markup.find('|').unwrap();
            let doc = Document {
                path: format!("/project/{dir}pages/Home.vue"),
                language: "vue".into(),
                version: 1,
                text: markup.replace('|', ""),
            };
            let locations =
                UniApp::default().definition(&doc, crate::events::position(&doc.text, idx));
            assert_eq!(
                locations.len(),
                usize::from(expected.is_some()),
                "{entry} {markup}"
            );
            if let Some(file) = expected {
                assert_eq!(locations[0].path, format!("/project/{dir}{file}"));
                if let Some(key) = needle {
                    assert_eq!(
                        locations[0].range.start,
                        crate::events::position(global, global.find(key).unwrap())
                    )
                }
            }
        }
    }
}

/// 从实际 hover 入口验证离线卡片、UTF-16 范围及全局 uni 的识别，排除字符串和遮蔽变量。
#[test]
fn official_api_hover_in_uni_projects() {
    use openidea_plugin::hover::HoverProvider;
    let mock = MockHost::install();
    for (dir, lang, file, marked, expected) in [
        (
            "",
            "vue",
            "Page.vue",
            "<script setup lang='ts'>/*😀*/ uni.show|Toast({title:'好'})</script>",
            Some("showToast"),
        ),
        (
            "apps/商城 A/src/",
            "typescript",
            "api.ts",
            "export const load = () => uni?.re|quest({url:'/api'})",
            Some("request"),
        ),
        (
            "",
            "javascript",
            "a.js",
            "uni.na|vigateTo({url:'/'})",
            Some("navigateTo"),
        ),
        (
            "",
            "vue",
            "a.vue",
            "<template><view>uni.show|Toast</view></template>",
            None,
        ),
        ("", "javascript", "a.js", "const s='uni.show|Toast()'", None),
        (
            "",
            "typescript",
            "a.ts",
            "function f(uni:any){uni.show|Toast()}",
            None,
        ),
        ("", "javascript", "a.js", "other.show|Toast()", None),
        ("", "javascript", "a.js", "uni.unknown|Api()", None),
    ] {
        let text = marked.replace('|', "");
        let at = crate::events::position(&text, marked.find('|').unwrap());
        let doc = Document {
            path: format!("/project/{dir}{file}"),
            language: lang.into(),
            version: 1,
            text,
        };
        if file == "Page.vue" {
            assert!(UniApp::default().hover(&doc, at).is_none());
        }
        mock.add_file(&format!("{dir}pages.json"), "{}");
        mock.add_file(&format!("{dir}manifest.json"), "{}");
        let card = UniApp::default().hover(&doc, at);
        assert_eq!(card.is_some(), expected.is_some(), "{marked}");
        if let Some(name) = expected {
            let card = card.unwrap();
            let start = doc.text.find(name).unwrap();
            let range = card.range.unwrap();
            assert_eq!(range.start, crate::events::position(&doc.text, start));
            assert_eq!(
                range.end,
                crate::events::position(&doc.text, start + name.len())
            );
            assert!(card.markdown.contains(&format!("uni.{name}")));
            assert!(card.markdown.contains("官方文档](https://uniapp.dcloud."));
            if name == "showToast" {
                for part in [
                    "显示消息提示框",
                    "title: string",
                    "icon:",
                    "ShowToastOptions",
                    "https://uniapp.dcloud.net.cn/api/ui/prompt.html#showtoast",
                ] {
                    assert!(card.markdown.contains(part), "{part}");
                }
            }
        }
    }
}

/// 审核中发现的跨文件、ref、继承和 Vuex 映射写法都从编辑器入口核对到具体声明。
#[test]
fn project_declarations_across_files_and_refs() {
    use openidea_plugin::providers::Providers;
    let mock = MockHost::install();
    let api = "function work(){}; const service={run:work}; export default service";
    let child = "<script>import shared from './fields'; export default {mixins:[shared], data(){return {\n// #ifdef H5\nmode:'网页'\n// #endif\n// #ifndef H5\nmode:'手机'\n// #endif\n}},methods:{start(){}}}</script>";
    let setup =
        "<script setup>const send=()=>1; const secret=0; defineExpose({start:send})</script>";
    let fields = "export default {props:{heading:String},emits:['done']}";
    for (file, text) in [
        ("pages.json", "{}"),
        ("manifest.json", "{}"),
        ("api.js", api),
        ("bridge.js", "export {default as actions} from './api'"),
        ("Child.vue", child),
        ("Setup.vue", setup),
        ("fields.js", fields),
    ] {
        mock.add_file(file, text)
    }
    let source = r#"<template><Child ref="box" :heading="value" @done="save"/><Setup ref="child"/><view>{{ canRead }}</view></template>
<script>
import Child from './Child.vue';import Setup from './Setup.vue';import {actions as api} from './bridge';import {mapGetters as getters} from 'vuex';
export default {components:{Child,Setup},computed:{...getters({canRead:'allowed'})},methods:{save(){api.run();this.$refs.box.start();this.$refs.child.start();this.$refs.child.secret}}}
</script>"#;
    for (marker, file, needle) in [
        ("api.r|un", "api.js", "work()"),
        ("from './b|ridge'", "bridge.js", "export"),
        ("this.$refs.b|ox", "page.vue", "box\""),
        ("box.st|art", "Child.vue", "start()"),
        ("child.st|art", "Setup.vue", "send="),
        ("child.se|cret", "", ""),
        (":hea|ding", "fields.js", "heading:"),
        ("@do|ne", "fields.js", "'done'"),
        ("{{ can|Read", "page.vue", "canRead:"),
    ] {
        let click = source.find(&marker.replace('|', "")).unwrap() + marker.find('|').unwrap();
        let doc = Document {
            path: "/project/page.vue".into(),
            language: "vue".into(),
            version: 1,
            text: source.into(),
        };
        let result = UniApp::default().definition(&doc, crate::events::position(source, click));
        if file.is_empty() {
            assert!(result.is_empty(), "{marker}");
            continue;
        }
        assert_eq!(result.len(), 1, "{marker}");
        let dest = match file {
            "api.js" => api,
            "bridge.js" => "export",
            "fields.js" => fields,
            "Child.vue" => child,
            "Setup.vue" => setup,
            _ => source,
        };
        assert_eq!(result[0].path, format!("/project/{file}"), "{marker}");
        assert_eq!(
            result[0].range.start,
            crate::events::position(dest, dest.find(needle).unwrap()),
            "{marker}"
        );
    }
}

/// Vue 2 具名插槽和 Vue 3 指令都指向接收组件的出口；动态名称与注释不能占用声明位置。
#[test]
fn named_slot_outlets() {
    use openidea_plugin::providers::Providers;
    let mock = MockHost::install();
    let child = "<template><!-- <slot name='heading'/> --><slot :name='heading'/><slot name='heading'/><slot/></template>";
    for (p, src) in [
        ("pages.json", "{}"),
        ("manifest.json", "{}"),
        ("Panel.vue", child),
    ] {
        mock.add_file(p, src)
    }
    for (html, key) in [
        ("<block slot='hea|ding'/>", "heading'/>"),
        ("<template v-slot:hea|ding/>", "heading'/>"),
        ("<template #de|fault/>", "slot/>"),
        ("<template #[hea|ding]/>", ""),
    ] {
        let marked = format!(
            "<template><Panel>{html}</Panel></template><script setup>import Panel from './Panel.vue'</script>"
        );
        let click = marked.find('|').unwrap();
        let doc = Document {
            path: "/project/Home.vue".into(),
            language: "vue".into(),
            version: 1,
            text: marked.replace('|', ""),
        };
        let result = UniApp::default().definition(&doc, crate::events::position(&doc.text, click));
        if key.is_empty() {
            assert!(result.is_empty());
            continue;
        }
        assert_eq!(result.len(), 1, "{html}");
        assert_eq!(result[0].path, "/project/Panel.vue");
        assert_eq!(
            result[0].range.start,
            crate::events::position(child, child.rfind(key).unwrap()),
            "{html}"
        );
    }
}

/// 复现父目录打开 workspace、用户配置 color-h5 指向 ColorUI-UniApp 的场景。
#[test]
fn saved_working_directory_controls_h5_and_build() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "process:hbuilderx-node",
        "process:hbuilderx-cli",
    ]);
    mock.set_project_root(Some("D:/Hbuildx/workspace"));
    for dir in ["", "ColorUI-UniApp/"] {
        for file in ["App.vue", "pages.json", "manifest.json"] {
            mock.add_file(&format!("{dir}{file}"), "{}");
        }
    }
    mock.add_file("manifest.json", r#"{"vueVersion":3}"#);
    mock.open_editor("D:/Hbuildx/workspace/App.vue", "vue", "", &[]);
    mock.on_process(H5_NODE, |args, _| {
        assert_eq!(
            &args[3..],
            ["2", "D:/Hbuildx/workspace/ColorUI-UniApp", "check"]
        );
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "H5 编译器：test".into(),
            stderr: String::new(),
        })
    });
    mock.on_process("hbuilderx-cli", |args, _| {
        assert_eq!(
            args,
            [
                "project",
                "open",
                "--path",
                "D:/Hbuildx/workspace/ColorUI-UniApp"
            ]
        );
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: vec![
            "process:hbuilderx-node".into(),
            "process:hbuilderx-cli".into(),
        ],
    };
    let ctx = mock.invocation();
    for cwd in [
        "D:/Hbuildx/workspace/ColorUI-UniApp",
        r"d:\Hbuildx\workspace\ColorUI-UniApp\",
        "$PROJECT_DIR$/ColorUI-UniApp",
        "./ColorUI-UniApp",
    ] {
        let snap = json!({"id":"user:5af148091","name":"color-h5","cwd":cwd});
        let result = plugin
            .run_command("prepare", &ctx, Some(&snap.to_string()))
            .unwrap()
            .unwrap();
        let patch: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(patch["cwd"], "D:/Hbuildx/workspace/ColorUI-UniApp");
        assert_eq!(patch["args"][4], patch["cwd"]);
        assert_eq!(patch["command"], H5_NODE);
    }
    let snap = json!({"cwd":"ColorUI-UniApp","params":{"uniTarget":"uni-build-web"}});
    let result = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap()
        .unwrap();
    let patch: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(patch["args"][3], "D:/Hbuildx/workspace/ColorUI-UniApp");
    // 不回退到能运行的父工程，也不能越过工作区边界。
    for cwd in [
        "missing",
        "../ColorUI-UniApp",
        "D:/Hbuildx/workspace2/ColorUI-UniApp",
        "E:/demo",
    ] {
        let snap = json!({"cwd":cwd}).to_string();
        assert!(plugin.run_command("prepare", &ctx, Some(&snap)).is_err());
    }
    assert_eq!(mock.process_runs().len(), 5);
}

/// 仅从 CLI 子工程读取脚本、包管理器和依赖。微信工具跟随编辑中的工程。
#[test]
fn child_cli_dependencies_and_wechat_output() {
    let mock = MockHost::install().with_capabilities(&[
        "project.read",
        "process:pnpm",
        "process:wechat-cli",
    ]);
    for path in [
        "node_modules",
        "yarn.lock",
        "apps/商城 A/src/pages.json",
        "apps/商城 A/src/manifest.json",
        "apps/商城 A/pnpm-lock.yaml",
    ] {
        mock.add_file(path, "{}");
    }
    mock.add_file(
        "apps/商城 A/package.json",
        r#"{"scripts":{"dev:mp-weixin":"uni"}}"#,
    );
    mock.add_file("package.json", "broken");
    let mut plugin = UniApp {
        grants: vec!["process:pnpm".into(), "process:wechat-cli".into()],
    };
    let snap = Some(r#"{"cwd":"apps/商城 A","params":{"uniTarget":"uni-weixin"}}"#);
    let ctx = mock.invocation();
    assert!(
        plugin
            .run_command("prepare", &ctx, snap)
            .unwrap_err()
            .to_string()
            .contains("pnpm install")
    );
    mock.add_dir("apps/商城 A/node_modules");
    let result = plugin.run_command("prepare", &ctx, snap).unwrap().unwrap();
    let patch: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(patch["cwd"], "/project/apps/商城 A");
    assert_eq!(patch["command"], "pnpm");
    assert_eq!(patch["args"], json!(["run", "dev:mp-weixin"]));
    mock.open_editor("/project/apps/商城 A/src/App.vue", "vue", "", &[]);
    mock.add_file("dist/dev/mp-weixin/app.json", "{}");
    assert!(plugin.run_command("wechat", &ctx, None).is_err());
    mock.add_file("apps/商城 A/dist/dev/mp-weixin/app.json", "{}");
    plugin.run_command("wechat", &ctx, None).unwrap();
    assert_eq!(
        mock.terminals()[0].args[2],
        "/project/apps/商城 A/dist/dev/mp-weixin"
    );
}

/// 排除依赖和编译产物；有多个候选时只有用户选中的项目可以启动。
#[test]
fn workspace_picker_handles_single_multiple_and_cancel() {
    let mock = MockHost::install();
    let ctx = mock.invocation();
    let project = ctx.project().unwrap();
    for dir in [
        "A",
        "node_modules/B",
        "dist/C",
        "A/unpackage/D",
        "A/uni_modules/E",
    ] {
        for file in ["pages.json", "manifest.json", "App.nvue"] {
            mock.add_file(&format!("{dir}/{file}"), "{}");
        }
    }
    assert_eq!(
        Layout::resolve(&project, &ctx, Some("")).unwrap().root,
        "/project/A"
    );
    for file in ["pages.json", "manifest.json"] {
        mock.add_file(&format!("nested/B/src/{file}"), "{}");
    }
    assert!(matches!(
        Layout::resolve(&project, &ctx, Some("/project")),
        Err(Error::Cancelled)
    ));
    mock.answer_next_prompt(Some(&["1"]));
    let layout = Layout::resolve(&project, &ctx, Some(".")).unwrap();
    assert_eq!(layout.root, "/project/nested/B");
    assert!(layout.cli);
    mock.open_editor("/project/A/pages/home.vue", "vue", "", &[]);
    assert_eq!(
        Layout::resolve(&project, &ctx, None).unwrap().root,
        "/project/A"
    );
}
