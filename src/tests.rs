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
/// 根布局即使安装业务依赖也使用独立编译器。动态配置延迟到运行时生成参数。
#[test]
fn hbuilder_and_plain_vue() {
    let mock = MockHost::install();
    mock.add_file("App.vue", "");
    mock.add_file("package.json", r#"{"dependencies":{"vue":"3"}}"#);
    assert!(UniApp::default().configurations("/project").is_empty());
    for f in ["pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    // 模拟动态列表丢失的状态。六个固定入口不依赖重新扫描，也不重复出现在动态列表。
    assert!(UniApp::default().configurations("/project").is_empty());
    let manifest = include_str!("../plugin.toml");
    for (id, title) in TARGETS {
        let entries: Vec<_> = manifest
            .split("[[contributes.runDetectors]]")
            .skip(1)
            .map(|block| block.split("[[").next().unwrap())
            .filter(|block| block.contains(&format!("id = \"{id}\"")))
            .collect();
        assert_eq!(entries.len(), 1, "{id}");
        assert!(entries[0].contains(title) && entries[0].contains("command = \"hbuilderx-node\""));
        assert!(entries[0].contains("\"pages.json\""));
        assert_eq!(
            entries[0].contains("\"src/pages.json\""),
            id == "uni-android"
        );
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
        assert_eq!(cfg.len(), 5);
        assert!(cfg.iter().all(|c| c.id.ends_with("-script")));
        assert_eq!(cfg[1].id, "uni-weixin-script");
        for (i, s) in [
            (0, "dev:h5"),
            (1, "dev:mp-weixin"),
            (2, "build:h5"),
            (3, "build:mp-weixin"),
            (4, script),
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

/// 没有设备时只监听编译，单设备仍需选择，取消不会启动应用。
#[test]
fn device_selection() {
    let mock = MockHost::install();
    assert_eq!(android_device(&json!({"devices":[]}), None).unwrap(), None);
    assert!(android_device(&Value::Null, None).is_err());
    let scan = json!({"devices":[{"name":"Pixel","udid":"emulator-5554"}]});
    mock.answer_next_prompt(None);
    assert_eq!(android_device(&scan, None), Err(Error::Cancelled));
    mock.answer_next_prompt(Some(&["emulator-5554"]));
    assert_eq!(
        android_device(&scan, None).unwrap(),
        Some(("emulator-5554".into(), false))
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

/// Android 使用内置 Node 选择设备，取消时不启动同步和编译。
#[test]
fn prepare_android_and_cancel() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    for f in ["pages.json", "manifest.json", "App.vue"] {
        mock.add_file(f, "{}");
    }
    mock.on_process(HX_NODE, |args, _| {
        let stdout = if args == ["-"] {
            r#"{"devices":[{"name":"One","udid":"A"},{"name":"Two","udid":"B"}]}"#
        } else {
            "uni-app 编译器：test"
        };
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        })
    });
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-android"}"#;
    mock.answer_next_prompt(Some(&["B"]));
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-node".into()],
        ..Default::default()
    };
    let result = plugin
        .run_command("prepare", &mock.invocation(), Some(snap))
        .unwrap()
        .unwrap();
    let result: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(result["command"], HX_NODE);
    assert_eq!(result["args"][5], "uni-android");
    assert_eq!(result["args"][7], "B");
    assert!(
        result["args"][1]
            .as_str()
            .unwrap()
            .contains("PushResources")
    );
    mock.answer_next_prompt(None);
    assert_eq!(
        plugin.run_command("prepare", &mock.invocation(), Some(snap)),
        Err(Error::Cancelled)
    );
}

/// 从配置页刷新到启动均使用内置 Node；固定设备必须复查，构建不得扫描或注入同步代码。
#[test]
fn android_form_and_saved_device() {
    use openidea_plugin::views::{ViewEvent, Views};
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    for path in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(path, "{}");
    }
    mock.set_setting("androidDevice", r#""B""#);
    mock.on_process(HX_NODE, |args, stdin| {
        let stdout = if args == ["-"] {
            assert!(stdin.unwrap().contains("devices"));
            r#"{"devices":[{"udid":"A","name":"MuMu","installed":true}]}"#
        } else {
            "uni-app 编译器：test"
        };
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp::default();
    let ctx = mock.invocation();
    let request = r#"{"op":"android-devices","seq":"s1"}"#;
    plugin
        .handle("target", ViewEvent::Message(request.into()), &ctx)
        .unwrap();
    assert!(
        mock.view_messages()
            .last()
            .unwrap()
            .1
            .contains("process:hbuilderx-node")
    );
    plugin.grants.push("process:hbuilderx-node".into());
    plugin
        .handle("target", ViewEvent::Message(request.into()), &ctx)
        .unwrap();
    let (view, reply) = mock.view_messages().pop().unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(view, "target");
    assert_eq!(reply["seq"], "s1");
    assert_eq!(reply["devices"][0]["name"], "MuMu");
    assert_eq!(reply["preferred"], "B");
    let mut snap = json!({"id":"plugin:lixuekang.uniapp:uni-android","detected":true,"params":{"androidDevice":"A"}});
    let run = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&run).unwrap()["args"][7], "A");
    snap["params"]["androidDevice"] = json!("lost");
    assert!(
        plugin
            .run_command("prepare", &ctx, Some(&snap.to_string()))
            .unwrap_err()
            .to_string()
            .contains("lost")
    );
    mock.on_process(HX_NODE, |args, _| {
        assert!(args.len() > 2, "构建时不应扫描设备");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    snap["params"]["uniTarget"] = json!("uni-build-android");
    let build = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap()
        .unwrap();
    let build: Value = serde_json::from_str(&build).unwrap();
    assert_eq!(build["args"].as_array().unwrap().len(), 7);
    assert!(!build["args"][1].as_str().unwrap().contains("PushResources"));
}

/// 真实走一遍文件选择、子项目扫描和自定义基座启动准备，防止不同工程之间误用 APK。
#[test]
fn android_custom_base_selection() {
    use openidea_plugin::views::{ViewEvent, Views};
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    for f in ["apps/demo/src/pages.json", "apps/demo/src/manifest.json"] {
        mock.add_file(f, "{}");
    }
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-node".into()],
        ..Default::default()
    };
    let ctx = mock.invocation();
    let apk = "/project/我的 基座.apk";
    mock.answer_next_prompt(Some(&[apk]));
    plugin
        .handle(
            "target",
            ViewEvent::Message(r#"{"op":"choose-apk","seq":7}"#.into()),
            &ctx,
        )
        .unwrap();
    let reply: Value = serde_json::from_str(&mock.view_messages().last().unwrap().1).unwrap();
    assert_eq!(reply["apk"], apk);
    mock.answer_next_prompt(None);
    plugin
        .handle(
            "target",
            ViewEvent::Message(r#"{"op":"choose-apk","seq":8}"#.into()),
            &ctx,
        )
        .unwrap();
    let cancelled: Value = serde_json::from_str(&mock.view_messages().last().unwrap().1).unwrap();
    assert!(cancelled["apk"].is_null());
    mock.on_process(HX_NODE, move |args, stdin| {
        assert!(args.iter().all(|arg| arg.len() <= 4096));
        let stdout = if let Some(script) = stdin {
            assert!(script.contains("function androidPackage"));
            assert!(!script.contains(apk));
            assert_eq!(&args[..3], ["-", "/project/apps/demo", "cli"]);
            if args.len() == 3 {
                json!({"devices":[], "error":"未找到自定义基座"}).to_string()
            } else {
                assert_eq!(args[3],apk);
                json!({"devices":[{"udid":"A","installed":true,"update":true}],"base":true,
                    "custom":{"apk":apk,"packageName":"test.example","appid":"__UNI__DEMO","sha256":"abc"}}).to_string()
            }
        } else { "uni-app 编译器：test".to_string() };
        Ok(openidea_plugin::ProcessOutput{status:Some(0),stdout,stderr:String::new()})
    });
    let params = json!({"uniTarget":"uni-android","androidDevice":"A","androidBase":"custom","androidApk":apk});
    let mut request = params.clone();
    request["op"] = json!("android-devices");
    request["cwd"] = json!("apps/demo");
    plugin
        .handle("target", ViewEvent::Message(request.to_string()), &ctx)
        .unwrap();
    let scan: Value = serde_json::from_str(&mock.view_messages().last().unwrap().1).unwrap();
    assert_eq!(scan["custom"]["packageName"], "test.example");
    let mut snap = json!({"cwd":"apps/demo","params":params});
    for answer in [false, true] {
        mock.answer_next_prompt(if answer { Some(&["yes"]) } else { None });
        let run = plugin
            .run_command("prepare", &ctx, Some(&snap.to_string()))
            .unwrap()
            .unwrap();
        let run: Value = serde_json::from_str(&run).unwrap();
        if answer {
            assert_eq!(run["args"][8], "install");
            let config: Value = serde_json::from_str(run["args"][9].as_str().unwrap()).unwrap();
            assert_eq!(config, scan["custom"]);
        } else {
            assert_eq!(run["args"].as_array().unwrap().len(), 7);
        }
    }
    snap["params"]["androidApk"] = Value::Null;
    let err = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap_err();
    assert!(err.to_string().contains("未找到自定义基座"));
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
        ..Default::default()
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
    plugin.grants.push(format!("process:{HX_NODE}"));
    mock.on_process(HX_NODE, |args, _| {
        assert_eq!(args.last().unwrap(), "check");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    for (manifest, expected) in [("{}", "2"), ("{ // Vue 3\n \"vueVersion\":3,}", "3")] {
        mock.add_file("manifest.json", manifest);
        let reply = plugin.run_command("prepare", &ctx, snap).unwrap().unwrap();
        let run: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(run["command"], HX_NODE);
        assert_eq!(run["args"][3], expected);
        assert_eq!(run["args"][4], "/project");
        assert_eq!(run["args"].as_array().unwrap().len(), 7);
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
    let scan = json!({"devices":[{"udid":"A"},{"udid":"B"}],"preferred":"B"});
    assert_eq!(
        android_device(&scan, None).unwrap(),
        Some(("B".into(), false))
    );
    assert_eq!(
        android_device(&scan, Some("A")).unwrap(),
        Some(("A".into(), false))
    );
    mock.answer_next_prompt(None);
    assert_eq!(android_device(&scan, Some("-pick")), Err(Error::Cancelled));
    assert!(
        android_device(&scan, Some("missing"))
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
    mock.on_process(HX_NODE, |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    // 根布局也可能有 dev:h5；清单入口必须使用其绑定的 Node，项目脚本另有入口。
    mock.add_file("package.json", r#"{"scripts":{"dev:h5":"uni"}}"#);
    let reply = plugin.run_command("prepare", &ctx, snap).unwrap().unwrap();
    let run: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(run["command"], HX_NODE);
    assert_eq!(run["args"][3], "2");
    mock.set_run_configurations(vec![PluginRunConfiguration {
        id: "uni-web".into(),
        program: HX_NODE.into(),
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
    let mock = MockHost::install().with_capabilities(&["project.read", "process:wechat-cli"]);
    for path in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(path, "{}");
    }
    let mut plugin = UniApp {
        grants: vec!["process:wechat-cli".into()],
        ..Default::default()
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
    assert_eq!(request("load", "")["tools"][0]["id"], HX_NODE);
    mock.on_process("wechat-cli", |_, _| {
        Err(Error::Failed(
            "wechat-cli was not found on PATH when this permission was allowed".into(),
        ))
    });
    assert!(
        request("check", "wechat-cli")["message"]
            .as_str()
            .unwrap()
            .contains("cli.bat")
    );
    assert_eq!(mock.opened_permissions(), 0);
    assert!(
        request("choose", "wechat-cli")["message"]
            .as_str()
            .unwrap()
            .contains("授权页")
    );
    assert_eq!(mock.opened_permissions(), 1);
    mock.on_process("wechat-cli", |args, _| {
        assert_eq!(args, ["open", "--help"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    assert!(
        request("check", "wechat-cli")["message"]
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

/// 设置页检查通过通知反馈，不再用错误样式显示成功结果。
#[test]
fn runtime_settings_actions_show_inline_results() {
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
        ..Default::default()
    };
    let ctx = mock.invocation();
    let mut action = |id| match plugin.run_command(id, &ctx, None) {
        Err(Error::Invalid(message)) => (false, message),
        Ok(None) => (
            true,
            mock.notifications()
                .last()
                .map(|notice| notice.body.clone())
                .unwrap_or_default(),
        ),
        other => panic!("设置按钮应显示页内错误或发送插件通知：{other:?}"),
    };
    mock.on_process(HX_NODE, |_, _| {
        Err(Error::Failed(
            "was not found on PATH when this permission was allowed".into(),
        ))
    });
    let (ok, notice) = action("runtime-report");
    assert!(!ok && notice.contains("需要配置：uni-app 独立编译器"));
    assert_eq!(mock.opened_permissions(), 0);
    mock.on_process(HX_NODE, |args, _| {
        assert_eq!(args.last().unwrap(), "check");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    let (ok, notice) = action("runtime-report");
    assert!(ok && notice.contains("检查通过：uni-app 独立编译器"));
    assert_eq!(
        mock.notifications().last().unwrap().level,
        openidea_plugin::NotificationLevel::Info
    );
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
    let (ok, notice) = action("runtime-report");
    assert!(ok && notice.contains("检查通过：npm"));
    mock.set_setting("runtimeTool", r#""wechat-cli""#);
    let (ok, notice) = action("runtime-report");
    assert!(!ok && notice.contains("cli.bat"));
    let (ok, notice) = action("runtime-bind");
    assert!(!ok && notice.contains("process:wechat-cli"));
    assert_eq!(mock.opened_permissions(), 1);
    mock.set_setting("runtimeTool", r#""other""#);
    let (ok, notice) = action("runtime-report");
    assert!(!ok && notice.contains("无法识别工具"));
    assert!(mock.revealed_views().is_empty());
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
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    mock.set_project_root(Some("D:/Hbuildx/workspace"));
    for dir in ["", "ColorUI-UniApp/"] {
        for file in ["App.vue", "pages.json", "manifest.json"] {
            mock.add_file(&format!("{dir}{file}"), "{}");
        }
    }
    mock.add_file("manifest.json", r#"{"vueVersion":3}"#);
    mock.open_editor("D:/Hbuildx/workspace/App.vue", "vue", "", &[]);
    mock.on_process(HX_NODE, |args, _| {
        assert_eq!(&args[3..5], ["2", "D:/Hbuildx/workspace/ColorUI-UniApp"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-node".into()],
        ..Default::default()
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
        assert_eq!(patch["command"], HX_NODE);
    }
    let snap = json!({"cwd":"ColorUI-UniApp","params":{"uniTarget":"uni-build-web"}});
    let result = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap()
        .unwrap();
    let patch: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(patch["args"][4], "D:/Hbuildx/workspace/ColorUI-UniApp");
    assert_eq!(patch["args"][5], "uni-build-web");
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
        ..Default::default()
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
    mock.add_file("apps/商城 A/dist/dev/mp-weixin/project.config.json", "{}");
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

/// HBuilderX 根布局的六个目标共用内置 Node，预检以外不再依赖桌面 CLI。
#[test]
fn all_targets_are_standalone_with_only_node() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:hbuilderx-node"]);
    for f in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(f, "{}");
    }
    mock.on_process(HX_NODE, |args, _| {
        assert!(args.iter().all(|a| a.len() <= 4096));
        let stdout = if args == ["-"] {
            r#"{"devices":[]}"#
        } else {
            "uni-app 编译器：test"
        };
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: vec!["process:hbuilderx-node".into()],
        ..Default::default()
    };
    for (target, _) in TARGETS {
        let snap = json!({"id":format!("plugin:lixuekang.uniapp:{target}"),"detected":true});
        let reply = plugin
            .run_command("prepare", &mock.invocation(), Some(&snap.to_string()))
            .unwrap()
            .unwrap();
        let patch: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(patch["command"], HX_NODE);
        assert_eq!(patch["args"][5], target);
        assert_eq!(patch["args"][6], "root");
        assert_eq!(patch["args"].as_array().unwrap().len(), 7);
    }
    assert!(mock.subscriptions().is_empty());
    assert!(mock.terminals().is_empty());
}

/// 微信只跟随当前工作区的对应进程。分块成功行、重复热更新、停止及启动取消都应正确收尾。
#[test]
fn wechat_opens_once_on_matching_success_and_unsubscribes() {
    use openidea_plugin::EventKind;
    let caps = [
        "project.read",
        "process:wechat-cli",
        "run.output",
        "process:npm",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    let event = |kind: &str, body: Value| Event::Other {
        kind: kind.into(),
        data: body.to_string(),
    };
    let output = |id: &str, text: &str| {
        event(
            "run-output",
            json!({"runId":id,"stream":"stdout","text":text}),
        )
    };
    for (key, dir) in [
        ("plugin:lixuekang.uniapp:target:9a1d", "子工程 A"),
        ("user:b", "B"),
    ] {
        for file in [
            "src/pages.json",
            "src/manifest.json",
            "node_modules",
            "dist/dev/mp-weixin/app.json",
            "dist/dev/mp-weixin/project.config.json",
        ] {
            mock.add_file(&format!("{dir}/{file}"), "{}");
        }
        mock.add_file(
            &format!("{dir}/package.json"),
            r#"{"scripts":{"dev:mp-weixin":"uni"}}"#,
        );
        let snap = json!({"id":key,"kind":"plugin:lixuekang.uniapp:target","cwd":dir,"params":{"uniTarget":"uni-weixin"}});
        plugin
            .run_command("prepare", &ctx, Some(&snap.to_string()))
            .unwrap();
        plugin.handle_events(
            &[event("run-started", json!({"id":dir,"config":key}))],
            &ctx,
        );
    }
    assert!(mock.subscriptions().contains(&EventKind::RunOutput));
    plugin.handle_events(
        &[
            output("unrelated", "DONE  Build complete."),
            output("子工程 A", "ERROR failed\n"),
            output("子工程 A", "DONE  Build com"),
        ],
        &ctx,
    );
    assert!(mock.terminals().is_empty());
    plugin.handle_events(
        &[
            output("子工程 A", "plete. Watching for changes...\n"),
            output("子工程 A", "DONE  Build complete."),
        ],
        &ctx,
    );
    assert_eq!(mock.terminals().len(), 1);
    assert_eq!(
        mock.terminals()[0].args,
        ["open", "--project", "/project/子工程 A/dist/dev/mp-weixin"]
    );
    assert_eq!(mock.timers().len(), 1);
    plugin.handle_events(
        &[
            event("run-exited", json!({"id":"B"})),
            output("B", "DONE  Build complete."),
        ],
        &ctx,
    );
    assert!(mock.subscriptions().is_empty() && mock.timers().is_empty());
    assert_eq!(mock.terminals().len(), 1);
    // 准备完成但宿主没有发出 run-started 时，定时回收挂起的订阅。
    plugin
        .wait_for_tool(
            &ctx.project().unwrap(),
            &json!({"id":"user:a"}),
            Tool::Weixin,
            "dist/dev/mp-weixin".into(),
        )
        .unwrap();
    let timer = mock.timers().into_keys().next().unwrap();
    plugin.handle_events(&[mock.fire_timer(&timer).unwrap()], &ctx);
    assert!(mock.subscriptions().is_empty() && plugin.devtools.is_empty());
    let timeout = mock.notifications().last().cloned().unwrap();
    assert!(timeout.title.contains("自动打开超时"));
    assert!(timeout.body.contains("/project/dist/dev/mp-weixin"));
}

/// 安装标准基座必须经过确认，拒绝时仍允许在本地编译。
#[test]
fn android_base_install_requires_confirmation() {
    let mock = MockHost::install();
    let devices = json!({"base":true,"devices":[{"udid":"emulator-5554","installed":false}]});
    mock.answer_next_prompt(None);
    assert_eq!(
        android_device(&devices, Some("emulator-5554")).unwrap(),
        None
    );
    mock.answer_next_prompt(Some(&["yes"]));
    assert_eq!(
        android_device(&devices, Some("emulator-5554")).unwrap(),
        Some(("emulator-5554".into(), true))
    );
}

/// 已授权但路径未绑定时，检查结果与运行时通知都要说明如何修复，编译仍然可以开始。
#[test]
fn wechat_binding_diagnostics_and_saved_config() {
    let caps = [
        "project.read",
        "process:hbuilderx-node",
        "process:wechat-cli",
        "run.output",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    let mut plugin = UniApp {
        grants: caps.iter().map(|v| v.to_string()).collect(),
        ..Default::default()
    };
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(&format!("示例/{file}"), "{}");
    }
    mock.open_editor("/project/示例/App.vue", "vue", "", &[]);
    mock.on_process(HX_NODE, |args, _| {
        assert_eq!(args[5], "uni-weixin");
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    mock.on_process("wechat-cli", |_, _| {
        Err(Error::Failed(
            "was not found on PATH when this permission was allowed".into(),
        ))
    });
    let ctx = mock.invocation();
    let report = match plugin.run_command("wechat-report", &ctx, None) {
        Err(Error::Invalid(message)) => message,
        other => panic!("缺少配置时应显示页内报告：{other:?}"),
    };
    for needle in ["示例", "未绑定", "cli.bat", "服务端口"] {
        assert!(report.contains(needle), "{report}");
    }
    plugin.run_command("create-wechat", &ctx, None).unwrap();
    let saved = mock.saved_run_configs();
    let (id, draft) = saved.first_key_value().unwrap();
    assert_eq!(draft.cwd.as_deref(), Some("/project/示例"));
    assert_eq!(draft.type_id, "target");
    assert_eq!(draft.params, [("uniTarget".into(), "uni-weixin".into())]);
    assert_eq!(mock.opened_edit_configurations(), [Some(id.clone())]);
    let snap =
        json!({"id":id, "detected":false, "cwd":draft.cwd, "params":{"uniTarget":"uni-weixin"}});
    let patch = plugin
        .run_command("prepare", &ctx, Some(&snap.to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&patch).unwrap()["command"],
        HX_NODE
    );
    assert!(mock.timers().is_empty());
    let notices = mock.notifications_with_actions();
    let warning = notices.last().unwrap();
    assert!(
        warning
            .notification
            .body
            .contains("示例/unpackage/dist/dev/mp-weixin"),
        "{:?}",
        notices
            .iter()
            .map(|n| &n.notification.body)
            .collect::<Vec<_>>()
    );
    assert!(
        warning.notification.body.contains("cli.bat")
            && !warning.notification.body.contains("run.output")
    );
    assert_eq!(warning.actions[0].command, "permissions");
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "node --help".into(),
            stderr: String::new(),
        })
    });
    assert!(
        plugin
            .wechat_cli_issue(&ctx.project().unwrap())
            .unwrap()
            .contains("未提供微信")
    );
}

/// 升级前的 CLI 微信项和重载后失效的脚本项均不得将包管理器参数传给内置 Node。
#[test]
fn cli_after_reload_prompts_until_scripts_are_listed() {
    let mock = MockHost::install().with_capabilities(&["project.read", "process:npm"]);
    let mut plugin = UniApp {
        grants: vec!["process:npm".into()],
        ..Default::default()
    };
    for file in ["src/manifest.json", "src/pages.json", "node_modules"] {
        mock.add_file(file, "{}");
    }
    mock.add_file("package.json", r#"{"scripts":{"dev:mp-weixin":"uni"}}"#);
    let ctx = mock.invocation();
    let snap = |id: &str| {
        json!({"id":format!("plugin:lixuekang.uniapp:{id}"),"command":"npm","detected":true})
            .to_string()
    };
    for id in ["uni-weixin", "uni-weixin-script"] {
        assert!(
            plugin
                .run_command("prepare", &ctx, Some(&snap(id)))
                .unwrap_err()
                .to_string()
                .contains("项目脚本")
        );
    }
    plugin.configurations("/project");
    let patch = plugin
        .run_command("prepare", &ctx, Some(&snap("uni-weixin-script")))
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&patch).unwrap()["args"],
        json!(["run", "dev:mp-weixin"])
    );
}

/// 支付宝运行和构建识别自定义产物目录，只为项目实际存在的脚本生成配置。
#[test]
fn alipay_targets_use_scripts_and_custom_output_dir() {
    let mock = MockHost::install();
    for file in ["pages.json", "manifest.json", "App.vue"] {
        mock.add_file(file, "{}");
    }
    mock.add_dir("node_modules");
    mock.add_file(
        "package.json",
        r#"{"scripts":{
            "dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=./unpackage/dist/dev/mp-weixin NODE_ENV=development UNI_PLATFORM=mp-weixin vue-cli-service uni-build --watch",
            "dev:mp-alipay":"cross-env UNI_OUTPUT_DIR=./unpackage/dist/dev/mp-alipay NODE_ENV=development UNI_PLATFORM=mp-alipay vue-cli-service uni-build --watch",
            "build:mp-weixin":"cross-env UNI_OUTPUT_DIR=./unpackage/dist/build/mp-weixin NODE_ENV=production UNI_PLATFORM=mp-weixin vue-cli-service uni-build",
            "build:mp-alipay":"cross-env UNI_OUTPUT_DIR=./unpackage/dist/build/mp-alipay NODE_ENV=production UNI_PLATFORM=mp-alipay vue-cli-service uni-build"
        }}"#,
    );
    let mut plugin = UniApp::default();
    let configs = plugin.configurations("/project");
    let ids: Vec<_> = configs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "uni-weixin-script",
            "uni-alipay-script",
            "uni-build-weixin-script",
            "uni-build-alipay-script"
        ]
    );
    assert_eq!(
        configs[1].name,
        "Uniapp Support · 运行支付宝小程序（项目脚本）"
    );
    assert_eq!(configs[1].args, ["run", "dev:mp-alipay"]);
    assert_eq!(configs[3].args, ["run", "build:mp-alipay"]);
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert!(layout.cli);
    assert_eq!(
        layout.output_for("uni-weixin", false).unwrap(),
        "unpackage/dist/dev/mp-weixin"
    );
    assert_eq!(
        layout.output_for("uni-alipay", false).unwrap(),
        "unpackage/dist/dev/mp-alipay"
    );
    assert_eq!(
        layout.output_for("uni-build-alipay", false).unwrap(),
        "unpackage/dist/build/mp-alipay"
    );

    // 没有 UNI_OUTPUT_DIR 时保持标准 CLI 默认目录；仅 alipay 脚本只生成支付宝配置。
    mock.add_file("package.json", r#"{"scripts":{"dev:mp-alipay":"uni"}}"#);
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert_eq!(
        layout.output_for("uni-alipay", false).unwrap(),
        "dist/dev/mp-alipay"
    );
    let configs = plugin.configurations("/project");
    let ids: Vec<_> = configs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["uni-alipay-script"]);
}

/// 支付宝首次编译成功后用 file URI 打开开发目录，自动打开时不重复弹窗。
#[test]
fn alipay_opens_once_on_matching_success() {
    use openidea_plugin::EventKind;
    let caps = [
        "project.read",
        "process:alipay-cli",
        "run.output",
        "process:npm",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in [
        "pages.json",
        "manifest.json",
        "App.vue",
        "node_modules",
        "unpackage/dist/dev/mp-alipay/app.json",
        "unpackage/dist/dev/mp-alipay/mini.project.json",
    ] {
        mock.add_file(file, "{}");
    }
    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-alipay":"cross-env UNI_OUTPUT_DIR=./unpackage/dist/dev/mp-alipay NODE_ENV=development UNI_PLATFORM=mp-alipay vue-cli-service uni-build --watch"}}"#,
    );
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    let snap = r#"{"id":"user:a","cwd":"","params":{"uniTarget":"uni-alipay"}}"#;
    let patch = plugin
        .run_command("prepare", &ctx, Some(snap))
        .unwrap()
        .unwrap();
    let patch: Value = serde_json::from_str(&patch).unwrap();
    assert_eq!(patch["args"], json!(["run", "dev:mp-alipay"]));
    assert!(mock.subscriptions().contains(&EventKind::RunOutput));
    let event = |kind: &str, body: Value| Event::Other {
        kind: kind.into(),
        data: body.to_string(),
    };
    plugin.handle_events(
        &[event(
            "run-started",
            json!({"id":"run-1","config":"user:a"}),
        )],
        &ctx,
    );
    plugin.handle_events(
        &[event(
            "run-output",
            json!({"runId":"run-1","stream":"stdout","text":"DONE  Build complete. The unpackage/dist/dev/mp-alipay directory is ready. Watching for changes...\n"}),
        )],
        &ctx,
    );
    // 重编译不得再启动一次，也不能弹出空白终端覆盖运行面板。
    plugin.handle_events(
        &[event(
            "run-output",
            json!({"runId":"run-1","stream":"stdout","text":"编译完成。正在监听文件变化"}),
        )],
        &ctx,
    );
    assert!(mock.terminals().is_empty());
    assert_eq!(plugin.alipay_processes.len(), 1);
    let (_, path) = &plugin.alipay_processes[0];
    assert_eq!(path, "/project/unpackage/dist/dev/mp-alipay");
    let command = devtools::alipay_command(path);
    assert_eq!(command.program, "alipay-cli");
    assert_eq!(
        command.args,
        [
            "--",
            "--windowMode",
            "lite",
            "--projectUri",
            "file:///project/unpackage/dist/dev/mp-alipay",
            "--volDriverChannelName",
            "HBuilderX",
            "--volDriverLaunchMode",
            "launchOnly"
        ]
    );
    // 只保留进程回收计时器，停止编译不会关闭工具，进程异常退出后给出手动导入路径。
    assert!(mock.subscriptions().is_empty());
    assert_eq!(mock.timers().len(), 1);
    plugin.handle_events(&[event("run-exited", json!({"id":"run-1"}))], &ctx);
    plugin.handle_events(&[mock.fire_timer(devtools::ALIPAY_TIMER).unwrap()], &ctx);
    assert_eq!(plugin.alipay_processes.len(), 1);
    plugin.alipay_processes[0].0.kill().unwrap();
    plugin.handle_events(&[mock.fire_timer(devtools::ALIPAY_TIMER).unwrap()], &ctx);
    assert!(plugin.alipay_processes.is_empty() && mock.timers().is_empty());
    let warning = mock.notifications().last().cloned().unwrap();
    assert!(
        warning
            .body
            .contains("/project/unpackage/dist/dev/mp-alipay")
    );
    assert_eq!(
        crate::devtools::path_uri("/project/子工程 A/dist"),
        "file:///project/%E5%AD%90%E5%B7%A5%E7%A8%8B%20A/dist"
    );
}

/// 支付宝未授权时仍继续编译，并在环境检查里给出授权提示。
#[test]
fn alipay_missing_grant_and_report() {
    let mock = MockHost::install();
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    let mut plugin = UniApp::default();
    let ctx = mock.invocation();
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-alipay","detected":true}"#;
    // 未授权内置 Node 时在工具检查前即提示绑定。
    assert!(plugin.run_command("prepare", &ctx, Some(snap)).is_err());
    let report = match plugin.run_command("alipay-report", &ctx, None) {
        Err(Error::Invalid(message)) => message,
        other => panic!("缺少配置时应显示页内报告：{other:?}"),
    };
    assert!(report.contains("process:alipay-cli"), "{report}");
    assert!(report.contains("macOS"), "{report}");
}

/// 配置完整时检查通过通知反馈，并明确区分已授权与启动尚未验证。
#[test]
fn configured_environment_is_not_reported_as_warning() {
    let caps = [
        "project.read",
        "process:alipay-cli",
        "process:npm",
        "run.output",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["pages.json", "manifest.json", "App.vue", "node_modules"] {
        mock.add_file(file, "{}");
    }
    mock.add_file("package.json", r#"{"scripts":{"dev:mp-alipay":"uni"}}"#);
    mock.on_process("npm", |args, _| {
        assert_eq!(args, ["--version"]);
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "10".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    assert!(
        plugin
            .run_command("alipay-report", &ctx, None)
            .unwrap()
            .is_none()
    );
    let notice = mock.notifications().last().cloned().unwrap();
    assert_eq!(notice.level, openidea_plugin::NotificationLevel::Info);
    assert!(
        notice.body.starts_with("✓ 支付宝运行环境已配置"),
        "{}",
        notice.body
    );
    assert!(
        notice.body.contains("支付宝开发者工具已授权，启动尚未验证"),
        "{}",
        notice.body
    );
    assert!(!notice.body.contains("请授权"), "{}", notice.body);
    mock.set_setting("runtimeTool", r#""alipay-cli""#);
    assert!(
        plugin
            .run_command("runtime-bind", &ctx, None)
            .unwrap()
            .is_none()
    );
    assert_eq!(mock.opened_permissions(), 1);
    let notice = mock.notifications().last().cloned().unwrap();
    assert_eq!(notice.level, openidea_plugin::NotificationLevel::Info);
    assert!(
        notice.body.contains("已授权，启动尚未验证"),
        "{}",
        notice.body
    );
    assert!(notice.body.contains("无需重复绑定"), "{}", notice.body);
    assert!(!notice.body.contains("尚未配置程序文件"), "{}", notice.body);
}

/// 内置编译器的产物路径不随项目脚本或旧目录改变，构建提示也使用内置目录。
#[test]
fn builtin_compiler_uses_builtin_output_even_with_project_scripts() {
    let caps = [
        "project.read",
        "process:hbuilderx-node",
        "process:wechat-cli",
        "run.output",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in [
        "App.vue",
        "pages.json",
        "manifest.json",
        "node_modules",
        "unpackage/dist/dev/mp-weixin/app.json",
        "unpackage/dist/dev/mp-weixin/project.config.json",
        "dist/dev/mp-weixin/app.json",
        "dist/dev/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"uni","build:h5":"uni"}}"#,
    );
    mock.on_process(HX_NODE, |args, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: if args.last().map(String::as_str) == Some("check") {
                "uni-app 编译器：test".into()
            } else {
                String::new()
            },
            stderr: String::new(),
        })
    });
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    let event = |kind: &str, body: Value| Event::Other {
        kind: kind.into(),
        data: body.to_string(),
    };
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-weixin","detected":true}"#;
    let patch = plugin
        .run_command("prepare", &ctx, Some(snap))
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&patch).unwrap()["command"],
        HX_NODE
    );
    plugin.handle_events(
        &[event(
            "run-started",
            json!({"id":"wx","config":"uni-weixin"}),
        )],
        &ctx,
    );
    plugin.handle_events(
        &[event(
            "run-output",
            json!({"runId":"wx","stream":"stdout","text":"DONE  Build complete. Watching for changes...\n"}),
        )],
        &ctx,
    );
    assert_eq!(
        mock.terminals()[0].args[2],
        "/project/unpackage/dist/dev/mp-weixin"
    );

    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-build-web","detected":true}"#;
    let patch = plugin
        .run_command("prepare", &ctx, Some(snap))
        .unwrap()
        .unwrap();
    let patch: Value = serde_json::from_str(&patch).unwrap();
    assert_eq!(patch["command"], HX_NODE);
    let notice = mock.notifications().last().cloned().unwrap();
    assert_eq!(notice.title, "本地构建");
    assert!(
        notice.body.contains("/project/unpackage/dist/build/h5"),
        "{}",
        notice.body
    );
    assert!(
        !notice.body.contains("/project/dist/build/h5"),
        "{}",
        notice.body
    );

    // 旧 CLI 目录不存在时仍按内置编译器路径打开并列出其他平台目录。
    let mock = MockHost::install().with_capabilities(&caps);
    for file in [
        "App.vue",
        "pages.json",
        "manifest.json",
        "node_modules",
        "unpackage/dist/dev/mp-weixin/app.json",
        "unpackage/dist/dev/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    mock.add_file("package.json", r#"{"scripts":{"dev:mp-weixin":"uni"}}"#);
    mock.on_process(HX_NODE, |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    let snap = r#"{"id":"plugin:lixuekang.uniapp:uni-weixin","detected":true}"#;
    plugin
        .run_command("prepare", &ctx, Some(snap))
        .unwrap()
        .unwrap();
    plugin.handle_events(
        &[event(
            "run-started",
            json!({"id":"wx2","config":"uni-weixin"}),
        )],
        &ctx,
    );
    plugin.handle_events(
        &[event(
            "run-output",
            json!({"runId":"wx2","stream":"stdout","text":"DONE  Build complete. Watching for changes...\n"}),
        )],
        &ctx,
    );
    assert_eq!(
        mock.terminals()[0].args[2],
        "/project/unpackage/dist/dev/mp-weixin"
    );
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert_eq!(
        layout.output_for("uni-alipay", true).unwrap(),
        "unpackage/dist/dev/mp-alipay"
    );
    assert_eq!(
        layout.output_for("uni-build-alipay", true).unwrap(),
        "unpackage/dist/build/mp-alipay"
    );
}

/// 根布局工程已有保存配置时，无关脚本不会把它们变成缺失脚本的 CLI 配置。
#[test]
fn root_layout_saved_configs_ignore_unrelated_scripts() {
    let caps = ["project.read", "process:hbuilderx-node", "process:npm"];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    mock.add_dir("node_modules");
    mock.on_process(HX_NODE, |args, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: if args.last().map(String::as_str) == Some("check") {
                "uni-app 编译器：test".into()
            } else {
                String::new()
            },
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();

    for (scripts, expected_ids) in [
        (r#"{"dev:other":"echo sample"}"#, Vec::<&str>::new()),
        (r#"{"dev:mp-alipay":"uni"}"#, vec!["uni-alipay-script"]),
    ] {
        mock.add_file("package.json", &format!(r#"{{"scripts":{scripts}}}"#));
        let configs = plugin.configurations("/project");
        let ids: Vec<_> = configs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, expected_ids);
        for target in ["uni-web", "uni-weixin", "uni-build-web"] {
            let snap = json!({
                "id": "user:saved",
                "detected": false,
                "cwd": "",
                "params": {"uniTarget": target}
            });
            let patch = plugin
                .run_command("prepare", &ctx, Some(&snap.to_string()))
                .unwrap()
                .unwrap();
            let patch: Value = serde_json::from_str(&patch).unwrap();
            assert_eq!(patch["command"], HX_NODE, "{target}");
            assert_eq!(patch["args"][5], target);
        }
    }
}

/// 已失效的用户配置必须要求重选，不能自动改为 H5 或执行以前保存的脚本。
#[test]
fn obsolete_run_target_requires_reselection() {
    let mock = MockHost::install();
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    let mut plugin = UniApp::default();
    let snap = json!({"id":"user:obsolete","params":{"uniTarget":"uni-obsolete"},"command":"npm"});
    let error = plugin
        .run_command("prepare", &mock.invocation(), Some(&snap.to_string()))
        .unwrap_err();
    assert!(error.to_string().contains("重新选择运行目标"));
    assert!(plugin.devtools.is_empty() && mock.terminals().is_empty());
}

/// 支付宝只授权未验证启动文件时明确显示“启动尚未验证”，内置 Node 的检查和绑定使用同一工程信息。
#[test]
fn alipay_report_marks_unverified_and_bind_matches_check() {
    let caps = [
        "project.read",
        "process:hbuilderx-node",
        "process:alipay-cli",
        "run.output",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    mock.on_process(HX_NODE, |args, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: if args.last().map(String::as_str) == Some("check") {
                "uni-app 编译器：test".into()
            } else {
                String::new()
            },
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    assert!(
        plugin
            .run_command("alipay-report", &ctx, None)
            .unwrap()
            .is_none()
    );
    let notice = mock.notifications().last().cloned().unwrap();
    assert_eq!(notice.level, openidea_plugin::NotificationLevel::Info);
    assert!(
        notice.body.contains("支付宝开发者工具已授权，启动尚未验证"),
        "{}",
        notice.body
    );
    assert!(!notice.body.contains("已就绪"), "{}", notice.body);

    mock.set_setting("runtimeTool", r#""alipay-cli""#);
    assert!(
        plugin
            .run_command("runtime-report", &ctx, None)
            .unwrap()
            .is_none()
    );
    assert!(
        mock.notifications()
            .last()
            .unwrap()
            .body
            .contains("启动尚未验证")
    );
    assert!(
        plugin
            .run_command("runtime-bind", &ctx, None)
            .unwrap()
            .is_none()
    );
    assert_eq!(mock.opened_permissions(), 1);
    let notice = mock.notifications().last().cloned().unwrap();
    assert!(
        notice.body.contains("已授权，启动尚未验证"),
        "{}",
        notice.body
    );
    assert!(notice.body.contains("无需重复绑定"), "{}", notice.body);

    mock.set_setting("runtimeTool", r#""hbuilderx-node""#);
    assert!(
        plugin
            .run_command("runtime-report", &ctx, None)
            .unwrap()
            .is_none()
    );
    assert!(
        mock.notifications()
            .last()
            .unwrap()
            .body
            .contains("检查通过：uni-app 独立编译器")
    );
    assert!(
        plugin
            .run_command("runtime-bind", &ctx, None)
            .unwrap()
            .is_none()
    );
    assert_eq!(mock.opened_permissions(), 2);
    let notice = mock.notifications().last().cloned().unwrap();
    assert!(
        notice.body.contains("已可用，无需重复绑定"),
        "{}",
        notice.body
    );
    assert!(!notice.body.contains("尚未配置程序文件"), "{}", notice.body);
}

/// 微信检查通过时保留服务端口确认提醒。
#[test]
fn wechat_success_report_keeps_port_reminder() {
    let caps = [
        "project.read",
        "process:hbuilderx-node",
        "process:wechat-cli",
        "run.output",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    mock.on_process(HX_NODE, |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "uni-app 编译器：test".into(),
            stderr: String::new(),
        })
    });
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    assert!(
        plugin
            .run_command("wechat-report", &ctx, None)
            .unwrap()
            .is_none()
    );
    let notice = mock.notifications().last().cloned().unwrap();
    assert_eq!(notice.level, openidea_plugin::NotificationLevel::Info);
    assert!(
        notice.body.contains("微信运行环境已就绪"),
        "{}",
        notice.body
    );
    assert!(notice.body.contains("服务端口"), "{}", notice.body);
}

/// 自定义产物目录正确处理引号、空格、工程内绝对路径，并拒绝工程外路径和未闭合引号。
#[test]
fn custom_output_dir_handles_quotes_spaces_and_absolute_paths() {
    let caps = ["project.read", "process:wechat-cli"];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    mock.on_process("wechat-cli", |_, _| {
        Ok(openidea_plugin::ProcessOutput {
            status: Some(0),
            stdout: "open --project".into(),
            stderr: String::new(),
        })
    });
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();

    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=\"output folder/mp-weixin\" NODE_ENV=development uni-build --watch"}}"#,
    );
    for file in [
        "output folder/mp-weixin/app.json",
        "output folder/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert_eq!(
        layout.output_for("uni-weixin", false).unwrap(),
        "output folder/mp-weixin"
    );
    plugin.run_command("wechat", &ctx, None).unwrap();
    assert_eq!(
        mock.terminals()[0].args[2],
        "/project/output folder/mp-weixin"
    );

    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=/project/absolute/mp-weixin uni-build --watch"}}"#,
    );
    for file in [
        "absolute/mp-weixin/app.json",
        "absolute/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert_eq!(
        layout.output_for("uni-weixin", false).unwrap(),
        "absolute/mp-weixin"
    );
    plugin.run_command("wechat", &ctx, None).unwrap();
    assert_eq!(mock.terminals()[1].args[2], "/project/absolute/mp-weixin");

    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=/tmp/outside uni-build --watch"}}"#,
    );
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert!(
        layout
            .output_for("uni-weixin", false)
            .unwrap_err()
            .contains("不在当前工程")
    );
    let error = plugin
        .run_command("wechat", &ctx, None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("不在当前工程"), "{error}");
    assert!(error.contains("手动导入"), "{error}");

    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=\"unclosed uni-build"}}"#,
    );
    let project = host::project_of("/project").unwrap();
    let layout = Layout::detect(&project, "").unwrap();
    assert!(
        layout
            .output_for("uni-weixin", false)
            .unwrap_err()
            .contains("引号")
    );
}

/// 指定输出目录缺失时，不得直接打开默认目录中的旧项目或不完整项目。
#[test]
fn manual_open_requires_current_complete_output_for_each_platform() {
    let caps = ["project.read", "process:wechat-cli", "process:alipay-cli"];
    for (menu, platform, manifest) in [
        ("wechat", "mp-weixin", "project.config.json"),
        ("alipay", "mp-alipay", "mini.project.json"),
    ] {
        let mock = MockHost::install().with_capabilities(&caps);
        for file in ["App.vue", "pages.json", "manifest.json"] {
            mock.add_file(file, "{}");
        }
        let custom = format!("custom/{platform}");
        mock.add_file("package.json", &json!({"scripts":{
            format!("dev:{platform}"):format!("cross-env UNI_OUTPUT_DIR={custom} uni -p {platform}")
        }}).to_string());
        let mut plugin = UniApp {
            grants: caps.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let ctx = mock.invocation();
        // 未生成、缺少平台清单、旧目录完整三种情况都不能静默启动旧项目。
        mock.add_file(&format!("dist/dev/{platform}/app.json"), "{}");
        for path in [
            format!("dist/dev/{platform}/{manifest}"),
            format!("{custom}/app.json"),
        ] {
            let error = plugin
                .run_command(menu, &ctx, None)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains(&custom) && error.contains(manifest),
                "{error}"
            );
            mock.add_file(&path, "{}");
        }
        assert!(plugin.run_command(menu, &ctx, None).is_err());
        assert!(mock.terminals().is_empty());
        mock.add_file(&format!("{custom}/{manifest}"), "{}");
        plugin.run_command(menu, &ctx, None).unwrap();
        let terminals = mock.terminals();
        if menu == "alipay" {
            assert!(terminals.is_empty());
            assert_eq!(plugin.alipay_processes.len(), 1);
            assert_eq!(plugin.alipay_processes[0].1, format!("/project/{custom}"));
        } else {
            assert_eq!(terminals.len(), 1);
            assert!(terminals[0].args.iter().any(|arg| arg.ends_with(&custom)));
        }
    }
}

/// 显式脚本目录未生成时，只有用户确认才打开内置目录。
#[test]
fn manual_open_confirms_alternative_builtin_output() {
    let caps = ["project.read", "process:wechat-cli"];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in [
        "App.vue",
        "pages.json",
        "manifest.json",
        "unpackage/dist/dev/mp-weixin/app.json",
        "unpackage/dist/dev/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    mock.add_file(
        "package.json",
        r#"{"scripts":{"dev:mp-weixin":"cross-env UNI_OUTPUT_DIR=custom/wx uni"}}"#,
    );
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    // 取消选择不应打开任何终端，确认后才使用所选完整目录。
    assert!(matches!(
        plugin.run_command("wechat", &ctx, None),
        Err(Error::Cancelled)
    ));
    assert!(mock.terminals().is_empty());
    mock.answer_next_prompt(Some(&["unpackage/dist/dev/mp-weixin"]));
    plugin.run_command("wechat", &ctx, None).unwrap();
    assert_eq!(
        mock.terminals()[0].args[2],
        "/project/unpackage/dist/dev/mp-weixin"
    );
}

/// 仅存在无关脚本时，不能打开历史 CLI 目录。
#[test]
fn manual_open_ignores_unrelated_script_output() {
    let caps = ["project.read", "process:wechat-cli"];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in [
        "App.vue",
        "pages.json",
        "manifest.json",
        "dist/dev/mp-weixin/app.json",
        "dist/dev/mp-weixin/project.config.json",
    ] {
        mock.add_file(file, "{}");
    }
    mock.add_file("package.json", r#"{"scripts":{"dev:other":"echo sample"}}"#);
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let error = plugin
        .run_command("wechat", &mock.invocation(), None)
        .unwrap_err();
    assert!(error.to_string().contains("unpackage/dist/dev/mp-weixin"));
    assert!(mock.terminals().is_empty());
}

/// 根布局只配置另一平台的脚本时，内置编译无需安装项目依赖，脚本目标仍需检查。
#[test]
fn report_checks_dependencies_only_for_the_selected_script() {
    let caps = [
        "project.read",
        "run.output",
        "process:hbuilderx-node",
        "process:npm",
        "process:wechat-cli",
        "process:alipay-cli",
    ];
    let mock = MockHost::install().with_capabilities(&caps);
    for file in ["App.vue", "pages.json", "manifest.json"] {
        mock.add_file(file, "{}");
    }
    for (tool, output) in [
        (HX_NODE, "uni-app 编译器：test"),
        ("wechat-cli", "open --project"),
        ("npm", "10.0.0"),
    ] {
        mock.on_process(tool, move |_, _| {
            Ok(openidea_plugin::ProcessOutput {
                status: Some(0),
                stdout: output.into(),
                stderr: String::new(),
            })
        });
    }
    let mut plugin = UniApp {
        grants: caps.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let ctx = mock.invocation();
    for (platform, builtin, script) in [
        ("mp-alipay", "wechat-report", "alipay-report"),
        ("mp-weixin", "alipay-report", "wechat-report"),
    ] {
        mock.add_file(
            "package.json",
            &json!({"scripts":{format!("dev:{platform}"):"uni"}}).to_string(),
        );
        plugin.run_command(builtin, &ctx, None).unwrap();
        assert!(
            mock.notifications()
                .last()
                .unwrap()
                .body
                .contains("独立编译器可用")
        );
        let error = plugin
            .run_command(script, &ctx, None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("npm install"), "{error}");
    }
}
