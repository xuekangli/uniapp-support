# Uniapp Support

<img src="./icon.svg" alt="Uniapp Support 图标" width="64" height="64">

Uniapp Support 让你在 OpenIDEA 中直接运行 uni-app 项目：在顶部选择 **H5、微信小程序或 Android**，即可启动项目并在 Run 窗口查看日志。它还能生成三端的本地发布资源，从 `pages.json` 跳到页面源码，并提供 Vue 代码片段。

支持 HBuilderX 创建的传统 uni-app 工程，以及使用 Vue 2 或 Vue 3 的 uni-app CLI 工程。当前版本 **0.1.7** 以 **OpenIDEA 0.1.58**（插件 API 1.21）为基准，主要开发环境为 Windows。插件 ID 为 `lixuekang.uniapp`。

## 开始前需要什么

| 你要做什么 | 需要准备 |
| --- | --- |
| 运行 HBuilderX 创建的工程 | 安装 HBuilderX。Windows 绑定其安装目录里的 `cli.exe`。项目即使有 npm 依赖，也不用因此改选 npm。 |
| 运行 CLI 工程的 H5 或微信小程序 | 安装项目需要的 Node.js 版本，在工程根目录用项目指定的 npm、pnpm 或 Yarn 安装依赖。插件会读取 `packageManager` 或锁文件。 |
| 在微信开发者工具中预览 | 安装微信开发者工具。需要由 IDE 打开时，在微信开发者工具中启用 CLI 服务端口；也可在编译结束后手动导入产物目录。 |
| 运行到 Android | 两种工程都需要 HBuilderX，以及已开启 USB 调试并授权的手机或已启动的模拟器。 |

## 安装插件并第一次运行 H5

1. 准备安装包 `lixuekang.uniapp-0.1.7.oiplugin`。从 [GitHub Releases](https://github.com/xuekangli/uniapp-support/releases) 的 **Assets** 下载该文件和同名 `.sha256` 校验文件。如果只有源码，可按下文「开发与验证」生成安装包。
2. 在 OpenIDEA 的 **设置 → 插件** 中，点齿轮 **管理插件 → 从插件包文件安装…**，选择下载好的 `.oiplugin`。
3. 打开并信任 uni-app **项目根目录**。对源码位于 `src/` 的 CLI 工程，打开同时包含 `package.json` 和 `src/` 的目录。进入 **设置 → 插件 → Uniapp Support → 运行环境**，保留 **当前项目的主要工具**，点 **检查工具**。结果直接显示在按钮下方。
   - 显示需要绑定时，点同页的 **选择程序文件…**。由 OpenIDEA 的原生权限页确认可执行文件。Windows 的 HBuilderX 选择安装目录里的 `cli.exe`。授权后回到运行环境再次检查。
   - OpenIDEA 0.1.58 的设置按钮只给校验提示提供页内文字位置，检查报告会使用这个位置和颜色。请以“检查通过”或“需要配置”的文字为准。包管理器、浏览器和固定安卓设备偏好在 **高级设置**。
4. 关闭设置，在主窗口顶部选择 **uni-app · 运行 H5**，点击 ▶。等 Run 窗口显示编译完成，打开日志中的本地地址预览。修改页面后可在同一窗口观察重新编译，结束时点击停止。

## 运行与本地构建

| 目标 | HBuilderX 工程 | CLI 工程 |
| --- | --- | --- |
| 运行 H5 | HBuilderX 启动 Web 开发服务 | 项目的 `dev:h5` |
| 运行微信小程序 | HBuilderX 调用微信开发者工具 | `dev:mp-weixin` 监听编译，首次完成后使用 **工具 → Uniapp Support：在微信开发者工具打开开发产物** |
| 运行 Android | HBuilderX 导入工程，查询设备并运行到真机或模拟器 | 同样通过 HBuilderX 安装和启动基座 |
| 构建 Web 静态文件 | HBuilderX `publish web` | `build:h5` |
| 构建微信小程序代码 | HBuilderX `publish mp-weixin` | `build:mp-weixin` |
| 构建 Android 本地资源 | HBuilderX `publish app-android --type appResource` | Vue 3 常用 `build:app`，Vue 2 常用 `build:app-plus` |

CLI 默认在 `dist/build/` 下生成生产产物，微信开发产物在 `dist/dev/mp-weixin/`。HBuilderX 默认在 `unpackage/` 下生成资源，微信开发产物在 `unpackage/dist/dev/mp-weixin/`。自定义脚本或输出目录时，以 Run 日志为准。

**Android 构建生成供原生工程打包的资源**。要获得可安装的 APK，还需完成原生打包或云打包。网页部署、微信上传也分别在相应平台完成。HBuilderX 本地发行可能需要登录 DCloud，并使用该账号有权限的应用标识。

## 编辑支持

- **跳转到页面**：在 `pages.json` 中按住 Ctrl 并点击页面路径（macOS 使用 Cmd），可打开主包或分包下的 `.vue`、`.nvue` 文件，支持含注释和条件编译的配置。
- **插入 Vue 片段**：在 Vue 模板中输入 `uni-view`、`uni-text`、`uni-scroll` 或 `uni-ifdef`，从补全列表插入对应组件或条件编译块。

## 常见问题

| 现象 | 处理方法 |
| --- | --- |
| 顶部没有 uni-app 运行配置 | 检查打开的目录。HBuilderX 工程根目录应有 `pages.json`、`manifest.json` 和 `App.vue` 或 `App.nvue`；常规 CLI 工程在 `src/` 下有这两个 JSON 文件。 |
| 已勾选 HBuilderX，仍提示找不到 `hbuilderx-cli` | 到 **运行环境 → 选择程序文件…**，在授权页的 `process:hbuilderx-cli` 一行点 **选择可执行文件…**，选中 HBuilderX 的 CLI 后重新检查。选择「全局」可跨项目复用。 |
| CLI 提示缺少依赖或运行脚本 | 缺依赖时在含 `package.json` 的目录执行 `npm install`、`pnpm install` 或 `yarn install`。缺脚本时，对照上表检查 `package.json` 的 `scripts` 是否包含该目标。 |
| 微信能编译，但开发者工具没有打开 | 等待生成 `app.json`，再用微信开发者工具导入上文对应的微信开发产物目录。 |
| Android 找不到设备 | 确认手机已接受 USB 调试授权，或模拟器已启动。高级设置中的设备序列号通常留空，一台设备会自动选中，多台时可选择。 |

## 插件权限

| 权限 | 用途及 Windows 配置 |
| --- | --- |
| `project.read` | 识别项目、读取脚本和清单，确认页面存在。 |
| `process:hbuilderx-cli` | 在插件权限的可执行文件选择器中绑定 HBuilderX 安装目录的 `cli.exe`。用于项目导入、设备枚举、运行与本地发行。 |
| `process:npm`、`process:pnpm`、`process:yarn` | 按工程的 `packageManager` 或锁文件调用已有脚本；只需授权实际使用的工具。Windows 可选择对应的 `.cmd`。先在工程根目录安装项目依赖。 |
| `process:wechat-cli` | 用工具菜单打开已生成的微信工程，Windows 绑定微信开发者工具目录的 `cli.bat`。 |

插件按参数数组调用工具，外部程序会运行项目自身的构建代码。工具升级后 OpenIDEA 可能要求重新核准可执行文件。网络访问与编译器的账号要求由外部工具管理。

## 开发与验证

安装 Rust 工具链后，在仓库根目录添加编译目标、安装匹配版本的 OpenIDEA CLI，再测试和打包：

```sh
rustup target add wasm32-wasip2
cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.58 ide-host --bin openidea-plugin
cargo test --locked
openidea-plugin build
openidea-plugin pack . --out dist/lixuekang.uniapp-0.1.7.oiplugin
openidea-plugin check dist/lixuekang.uniapp-0.1.7.oiplugin
```

以上命令会在 `dist/` 下生成可从磁盘安装的本地测试包。开发时也可执行 `openidea-plugin link`，在设置的插件页重新扫描。执行 `node tests/make-fixtures.mjs` 会在 `.local/测试 工程/` 中生成 HBuilderX、Vue 2 CLI 和 Vue 3 CLI 示例。Vue 2 示例使用 `npm install --legacy-peer-deps`，Vue 3 示例使用 `npm install`。测试账号相关的发行或 Android 真机启动时，请使用自己的测试 AppID 和设备。

## GitHub Release 与 OpenIDEA 市场

插件独立使用 MIT 许可证。源码托管在 [xuekangli/uniapp-support](https://github.com/xuekangli/uniapp-support)，发布者命名空间为 `lixuekang`。首次发布在仓库外生成一次私钥，之后沿用。以下命令以 PowerShell 为例，私钥路径可替换为自己的安全位置。

```powershell
$keyPath = "$env:USERPROFILE/.openidea-signing/lixuekang-openidea.key"
New-Item -ItemType Directory -Force (Split-Path $keyPath) | Out-Null
if (!(Test-Path -LiteralPath $keyPath)) { openidea-plugin keygen $keyPath }
New-Item -ItemType Directory -Force release | Out-Null
$package = "release/lixuekang.uniapp-0.1.7.oiplugin"
openidea-plugin build
if ($LASTEXITCODE -ne 0) { throw "插件构建失败" }
openidea-plugin pack . --publisher lixuekang --key $keyPath --out $package
if ($LASTEXITCODE -ne 0) { throw "签名打包失败" }
openidea-plugin check $package
if ($LASTEXITCODE -ne 0) { throw "安装包校验失败" }
$hash = (Get-FileHash $package -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $package -Leaf)" | Set-Content "$package.sha256" -Encoding ascii
```

把签名包和对应的 SHA-256 附到 GitHub 的 `v0.1.7` Release。向社区注册表提交 PR：首次添加 `publishers/lixuekang.toml`（公钥与实际 GitHub 账号），并添加 `plugins/lixuekang.uniapp.toml`（源码仓库、版本、签名包下载地址及其 SHA-256）。每次签名、改包都需要重新计算摘要。[市场收录格式与示例](https://github.com/l0ng-ai/openidea-plugins#publishing-a-plugin) · [OpenIDEA 0.1.58 插件规范](https://github.com/l0ng-ai/openidea/blob/v0.1.58/plugins/README.md)

## 许可证

[MIT License](./LICENSE)
