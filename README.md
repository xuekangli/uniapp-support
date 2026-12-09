# uni-app for OpenIDEA

在 OpenIDEA 的运行配置中运行和构建传统 uni-app（Vue 2 / Vue 3）工程。支持 HBuilderX 根目录工程和源码位于 `src/` 的 CLI 工程。插件 ID 为 `lixuekang.uniapp`，0.1.0 以 OpenIDEA 0.1.58（插件 API 1.21）为基准，主要开发环境为 Windows。

## 安装与使用

1. 在 OpenIDEA 的 **设置 → 插件 → 管理插件 → 从插件包文件安装…** 选择 `lixuekang.uniapp-0.1.0.oiplugin`。用同目录的 SHA-256 文件核对下载完整性。
2. 打开并信任自己的工程根目录，CLI 工程打开含 `package.json` 的目录。在插件权限中允许项目读取，按所用工具授权外部程序。HBuilderX 工程推荐 HBuilderX 5.38 或以上。
3. 从顶部运行配置选择 **uni-app · 运行 H5**、**运行微信小程序** 或 **运行 Android**，点击运行。在 Run 窗口看编译和错误日志、停止或重新运行。Android 需要已启用 USB 调试的手机或已启动的模拟器。连接多台时选择设备。
4. 使用另外三个「构建」配置生成本地生产资源。微信上传、网页托管和云打包均由开发者另行操作。HBuilderX 本地发行也可能要求登录 DCloud 并使用该账号有权限的有效应用标识。
5. 在 `pages.json` 的页面路径上按 Ctrl 并单击（macOS 使用 Cmd），打开主包或分包页面。在 Vue 模板内输入 `uni-view`、`uni-text`、`uni-scroll`、`uni-ifdef` 使用代码片段。

| 目标 | HBuilderX 工程 | CLI 工程 |
| --- | --- | --- |
| H5 运行 | HBuilderX 启动 Web 开发服务 | 项目的 `dev:h5` |
| 微信运行 | HBuilderX 调用微信开发者工具 | `dev:mp-weixin` 监听编译，首次完成后使用 **工具 → uni-app：在微信开发者工具打开开发产物** |
| Android 运行 | HBuilderX 导入工程，查询设备并运行到真机或模拟器 | 同样通过 HBuilderX 安装和启动基座 |
| Web / 微信本地构建 | HBuilderX `publish web` / `publish mp-weixin` | `build:h5` / `build:mp-weixin` |
| Android 本地资源 | HBuilderX `publish app-android --type appResource` | Vue 3 常用 `build:app`，Vue 2 常用 `build:app-plus` |

CLI 默认产物位于 `dist/build/`，微信开发产物为 `dist/dev/mp-weixin/`。HBuilderX 默认在 `unpackage/` 下生成资源，微信开发产物位于 `unpackage/dist/dev/mp-weixin/`。自定义脚本、输出目录或不同编译器版本请以 Run 控制台实际输出为准。Android 发布得到可用于原生打包的资源。微信工具需要开启本地 CLI 服务端口；也可直接在微信开发者工具导入生成目录。

### 权限和依赖

| 权限 | 用途及 Windows 配置 |
| --- | --- |
| `project.read` | 识别项目、读取脚本和清单，确认页面存在。 |
| `process:hbuilderx-cli` | 在插件权限的可执行文件选择器中绑定 HBuilderX 安装目录的 `cli.exe`。用于项目导入、设备枚举、运行与本地发行。 |
| `process:npm`、`process:pnpm`、`process:yarn` | 按工程的 `packageManager` 或锁文件调用已有脚本；只需授权实际使用的工具。Windows 可选择对应的 `.cmd`。先在工程根目录安装项目依赖。 |
| `process:wechat-cli` | 用工具菜单打开已生成的微信工程，Windows 绑定微信开发者工具目录的 `cli.bat`。 |

插件按参数数组调用工具，外部程序会运行项目自身的构建代码。工具升级后 OpenIDEA 可能要求重新核准可执行文件。网络访问与编译器的账号要求由外部工具管理。

## 开发与验证

安装 Rust、`wasm32-wasip2` 目标和 OpenIDEA 官方 CLI。在仓库根目录执行：

```sh
cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.58 ide-host --bin openidea-plugin
cargo test --locked
openidea-plugin build
openidea-plugin link
```

在设置的插件页重新扫描后测试。运行 `node tests/make-fixtures.mjs` 在忽略提交的 `.local/测试 工程/` 中生成 HBuilderX、Vue 2 CLI 和 Vue 3 CLI 示例；Vue 2 使用 `npm install --legacy-peer-deps`，Vue 3 使用 `npm install`。示例中的 DCloud / 微信标识是测试值。涉及账号的发行及真机验收请使用自己的测试 AppID 和设备。

## GitHub Release 与 OpenIDEA 市场

插件独立使用 MIT 许可证。创建 GitHub 仓库并推送源码，发布者命名空间为 `lixuekang`。首次发布在仓库外生成一次私钥，之后沿用。以下命令以 PowerShell 为例，私钥路径可替换为自己的安全位置。

```powershell
openidea-plugin keygen "$env:USERPROFILE/lixuekang-openidea.key"
openidea-plugin build
openidea-plugin pack . --publisher lixuekang --key "$env:USERPROFILE/lixuekang-openidea.key" --out release/lixuekang.uniapp-0.1.0.oiplugin
openidea-plugin check release/lixuekang.uniapp-0.1.0.oiplugin
Get-FileHash release/lixuekang.uniapp-0.1.0.oiplugin -Algorithm SHA256
```

把签名包和对应的 SHA-256 附到 GitHub 的 `v0.1.0` Release。向社区注册表提交 PR：首次添加 `publishers/lixuekang.toml`（公钥与实际 GitHub 账号），并添加 `plugins/lixuekang.uniapp.toml`（源码仓库、版本、签名包下载地址及其 SHA-256）。每次签名、改包都需要重新计算摘要。[市场收录格式与示例](https://github.com/l0ng-ai/openidea-plugins#publishing-a-plugin) · [OpenIDEA 0.1.58 插件规范](https://github.com/l0ng-ai/openidea/blob/v0.1.58/plugins/README.md)
