# Uniapp Support

<img src="./icon.svg" alt="Uniapp Support 图标" width="64" height="64">

Uniapp Support 为 OpenIDEA 提供 uni-app 项目的开发、运行和本地构建支持。支持 HBuilderX 工程以及 Vue 2、Vue 3 的 uni-app CLI 工程，可运行 H5、微信小程序和 Android。

**0.2.0 新功能**　支持在一个工作区中运行和编辑多个 uni-app 子工程。已为每个配置指定工作目录的用户可以直接沿用原配置。[查看更新说明](./CHANGELOG.md)

兼容基准为 OpenIDEA 0.1.58（插件 API 1.21），主要验证环境为 Windows。插件 ID 为 `lixuekang.uniapp`。

## 开始前需要什么

| 你要做什么 | 需要准备 |
| --- | --- |
| 运行 HBuilderX 工程的 H5 | 安装含对应 uni-app 编译器的 HBuilderX，首次选择其内置 Node（Windows 为 `plugins/node/node.exe`）。之后直接在 OpenIDEA 运行，HBuilderX 可以关闭。 |
| HBuilderX 工程的微信、Android 和本地构建 | 启动 HBuilderX，绑定安装目录中的 `cli.exe`。 |
| 运行 CLI 工程的 H5 或微信小程序 | 安装项目需要的 Node.js 版本，在工程根目录用项目指定的 npm、pnpm 或 Yarn 安装依赖。插件会读取 `packageManager` 或锁文件。 |
| 在微信开发者工具中预览 | 安装微信开发者工具。需要由 IDE 打开时，在微信开发者工具中启用 CLI 服务端口；也可在编译结束后手动导入产物目录。 |
| 运行到 Android | 两种工程都需要 HBuilderX，以及已开启 USB 调试并授权的手机或已启动的模拟器。 |

## 安装插件并第一次运行 H5

1. 打开 **设置 → 插件 → 插件市场**，搜索 **Uniapp Support** 并安装。已安装的用户可在插件详情的 **新功能** 标签查看当前版本的变化。
2. 如需安装指定版本，可使用本地构建的 `.oiplugin`，或从 [GitHub Releases](https://github.com/xuekangli/uniapp-support/releases) 下载已发布版本及其校验文件。在插件设置页点击齿轮，选择 **管理插件 → 从插件包文件安装…**。安装后即可使用编辑功能；首次运行 H5 时再继续后两步。
3. 打开并信任 uni-app **项目根目录**，或按下文[多项目工作区](#多项目工作区)的说明打开上级目录。对源码位于 `src/` 的 CLI 工程，打开同时包含 `package.json` 和 `src/` 的目录。进入 **设置 → 插件 → Uniapp Support → 运行环境**，保留 **当前项目的主要工具**，点 **检查工具**。结果直接显示在按钮下方。
   - 显示需要绑定时，点同页的 **选择程序文件…**。由 OpenIDEA 的原生权限页确认可执行文件。Windows 的 HBuilderX 工程运行 H5 时，在 **H5 独立编译器** 一行选择安装目录里的 `plugins/node/node.exe`。选「全局」后其他项目可复用。授权后即可点运行。
   - OpenIDEA 0.1.58 的设置按钮只给校验提示提供页内文字位置，检查报告会使用这个位置和颜色。请以“检查通过”或“需要配置”的文字为准。包管理器和固定安卓设备偏好在 **高级设置**。
4. 关闭设置，在主窗口顶部选择 **Uniapp Support · 运行 H5**，点击 ▶。根布局项目也可以点 **工具 → Uniapp Support · 运行 H5**；CLI 工程用 **运行 H5（项目脚本）** 执行项目自己的 `dev:h5`。等 Run 窗口显示编译完成，打开日志中的本地地址预览。修改页面后可在同一窗口观察重新编译，结束时点击停止。

## 多项目工作区

例如打开的目录是 `D:/Hbuildx/workspace`，里面有 `ColorUI-UniApp` 和 `apps/商城` 两个项目。

1. 打开顶部的 **编辑运行配置**，添加 **Uniapp Support**，命名为 `color-h5`，目标选 **运行 H5**。
2. 将 **工作目录** 设为 `D:/Hbuildx/workspace/ColorUI-UniApp`，也可填写 `$PROJECT_DIR$/ColorUI-UniApp` 或 `ColorUI-UniApp`。已有配置指向该目录时无需重建。
3. 为另一个项目新建一条配置，工作目录填 `apps/商城`。CLI 工程选包含 `package.json` 和 `src` 的目录。保存后在顶部切换配置即可运行。

直接打开单工程仍可使用自动生成的运行配置。打开父目录时，按需添加上述配置。若工作目录留空或指向工作区根目录，插件先检查根目录本身，再从工作区索引中查找子工程。只有一个时直接使用，有多个时弹出列表。若工程未被索引，请直接指定工作目录。显式指定的子目录无效时会停止启动，避免运行其他项目。

编辑器中的组件、页面、`@/` 导入和 uni API 提示按文件所属工程解析。检查运行环境、打开微信开发产物时，建议先打开目标工程的源文件。

## 运行与本地构建

| 目标 | HBuilderX 工程 | CLI 工程 |
| --- | --- | --- |
| 运行 H5 | 用 HBuilderX 内置 Node 启动 Vue 2 / Vue 3 开发服务，可关闭 HBuilderX | 项目的 `dev:h5` |
| 运行微信小程序 | HBuilderX 调用微信开发者工具 | `dev:mp-weixin` 监听编译，首次完成后使用 **工具 → Uniapp Support：在微信开发者工具打开开发产物** |
| 运行 Android | HBuilderX 导入工程，查询设备并运行到真机或模拟器 | 同样通过 HBuilderX 安装和启动基座 |
| 构建 Web 静态文件 | HBuilderX `publish web` | `build:h5` |
| 构建微信小程序代码 | HBuilderX `publish mp-weixin` | `build:mp-weixin` |
| 构建 Android 本地资源 | HBuilderX `publish app-android --type appResource` | Vue 3 常用 `build:app`，Vue 2 常用 `build:app-plus` |

CLI 默认在 `dist/build/` 下生成生产产物，微信开发产物在 `dist/dev/mp-weixin/`。HBuilderX 默认在 `unpackage/` 下生成资源，微信开发产物在 `unpackage/dist/dev/mp-weixin/`。自定义脚本或输出目录时，以 Run 日志为准。

**Android 构建生成供原生工程打包的资源**。要获得可安装的 APK，还需完成原生打包或云打包。网页部署、微信上传也分别在相应平台完成。HBuilderX 本地发行可能需要登录 DCloud，并使用该账号有权限的应用标识。

## 编辑支持

- **uni API 悬停帮助**。把鼠标停在 `uni.showToast` 的 `showToast` 上，即可查看官方方法签名、中文说明、常用参数，并点击「查看 uni.showToast 官方文档」。内置 249 个 API 的资料，支持 Vue 脚本块和 JS/TS 文件。悬停可离线使用，打开官网链接需要联网。[DCloud 官方示例](https://uniapp.dcloud.net.cn/api/ui/prompt.html#showtoast)
- **跳转到组件源码**：在模板的开始或结束标签上按 Ctrl + 点击（macOS 使用 Cmd）。例如，`<ptms-home>` 会按 `components: { ptmsHome }` 的默认导入打开对应文件。支持注册别名、`<script setup>` 默认导入、`@/` 与相对路径指向的 `.vue` 或 `.nvue` 文件。也会读取工程根目录或源码目录的 `main.js`、`main.ts`，识别 Vue 2 的 `Vue.component('名称', 导入组件)`，以及 Vue 3 通过 `createApp` 或 `createSSRApp` 创建的应用上的同类注册。支持工程内的 easycom 自定义路径规则。启用自动扫描时，也支持 `components/标签名/标签名.vue` 和同名 `uni_modules` 模块的标准目录。
- **模板和脚本中的声明跳转**。打开 uni-app 工程，按住 Ctrl 点击名字（macOS 用 Cmd），或执行 IDE 的「跳转到声明」。例如，点 `@click="NavChange"` 里的 `NavChange` 会跳到方法，点 `{{ form.count }}` 中的 `count` 会跳到 `data` 返回对象里的字段。安装插件即可使用这些跳转，工程可没有 `jsconfig.json`、`tsconfig.json`、`node_modules` 或额外的 Vue 类型文件。
- **Vue 2 和 Vue 3**。支持 Options API 的 `props`、`data`、`computed`、`methods`、`inject`、`setup()` 返回对象、静态导入的默认 mixin 和 `extends`，以及 `<script setup>` 的变量、函数、导入、`defineProps` 运行时声明、类型字面量、本地接口和从工程内 TS 文件导入的接口或类型别名。循环、插槽解构和表达式内的函数参数优先跳到就近声明。在组件标签上点击传入的 prop 或监听的事件名，可以查看子组件中显式声明的 props 或 emits。
- **本地模块和样式**。支持 JS/TS 的词法作用域、相对路径与 `@/` 导入、导出别名和转导出。点击模板静态类名、类绑定里的字面量或对象键，可以定位本组件 `<style>` 中的类选择器。
- **引用子组件和插槽**。从 `this.$refs.picker` 跳到模板中的静态 `ref="picker"`，点 `this.$refs.picker.open()` 的方法名可定位到子组件方法或 `defineExpose` 显式公开的成员。具名插槽支持 `slot="content"`、`v-slot:right` 和 `#header`，目标是接收组件内对应的 `<slot>`。同一 uni_modules 模块中提供的多个组件也可识别。
- **业务模块与 Vuex**。点击导入对象上的方法可以沿默认导出、别名、对象简写和转导出找到实现。点击本地静态 import/export 的路径可以打开对应文件。Vuex 映射成员可定位到当前组件的映射声明；条件编译导致整段脚本无法解析时，仍可定位分支外的公共声明。
- **覆盖范围**。插件根据工程中可读取的源码定位静态声明。第三方库的复杂类型推导、具有动态名称的组件或属性、运行时注入的全局成员等仍取决于 IDE 语言服务和工程实际提供的类型信息。跳转功能只需读取工程，不会生成配置或类型文件。
- **跳转到页面**：在 `pages.json` 中按住 Ctrl 并点击页面路径（macOS 使用 Cmd），可打开主包或分包下的 `.vue`、`.nvue` 文件，支持含注释和条件编译的配置。
- **插入 Vue 片段**：在 Vue 模板中输入 `uni-view`、`uni-text`、`uni-scroll` 或 `uni-ifdef`，从补全列表插入对应组件或条件编译块。

## 常见问题

| 现象 | 处理方法 |
| --- | --- |
| 顶部没有 uni-app 运行配置 | 多项目工作区请按上文添加配置并指定工作目录。HBuilderX 工程根目录应有 `pages.json`、`manifest.json` 和 `App.vue` 或 `App.nvue`；常规 CLI 工程在 `src/` 下有这两个 JSON 文件。 |
| 已勾选 HBuilderX，仍提示找不到 `hbuilderx-cli` | 到 **运行环境 → 选择程序文件…**，在授权页的 `process:hbuilderx-cli` 一行点 **选择可执行文件…**，选中 HBuilderX 的 CLI 后重新检查。选择「全局」可跨项目复用。 |
| CLI 提示缺少依赖或运行脚本 | 缺依赖时在含 `package.json` 的目录执行 `npm install`、`pnpm install` 或 `yarn install`。缺脚本时，对照上表检查 `package.json` 的 `scripts` 是否包含该目标。 |
| 微信能编译，但开发者工具没有打开 | 等待生成 `app.json`，再用微信开发者工具导入上文对应的微信开发产物目录。 |
| Android 找不到设备 | 确认手机已接受 USB 调试授权，或模拟器已启动。高级设置中的设备序列号通常留空，一台设备会自动选中，多台时可选择。 |

## 插件权限

| 权限 | 用途及 Windows 配置 |
| --- | --- |
| `project.read` | 识别项目、读取脚本与清单，查找页面、组件及符号声明，识别 uni API 的使用位置。 |
| `process:hbuilderx-node` | 独立运行 H5。选择 HBuilderX 安装目录中的 `plugins/node/node.exe`，插件从同一安装中查找编译器和 Sass 扩展。 |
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
openidea-plugin pack . --out dist/lixuekang.uniapp-0.2.0.oiplugin
openidea-plugin check dist/lixuekang.uniapp-0.2.0.oiplugin
```

需要更新悬停资料时，可在插件仓库执行 `npm install --prefix .local/api-metadata --ignore-scripts --legacy-peer-deps typescript@5.9.3 @dcloudio/types@3.4.32`，再执行 `node scripts/generate-api-docs.cjs`。生成的索引随源码提交，正常构建和使用插件都无需执行此步骤。

通过 `python tests/standalone-h5.py "<HBuilderX 安装目录>/plugins/node/node.exe"` 可直接验证两个 Vue 版本的 H5 编译、SCSS、热更新与停止。

以上命令会在 `dist/` 下生成可从磁盘安装的本地测试包。开发时也可执行 `openidea-plugin link`，在设置的插件页重新扫描。执行 `node tests/make-fixtures.mjs` 会在 `.local/测试 工程/` 中生成 HBuilderX、Vue 2 CLI 和 Vue 3 CLI 示例。Vue 2 示例使用 `npm install --legacy-peer-deps`，Vue 3 示例使用 `npm install`。测试账号相关的发行或 Android 真机启动时，请使用自己的测试 AppID 和设备。

## GitHub Release 与 OpenIDEA 市场

插件源码使用 MIT 许可证，API 帮助索引的授权见文末。源码托管在 [xuekangli/uniapp-support](https://github.com/xuekangli/uniapp-support)，发布者命名空间为 `lixuekang`。首次发布在仓库外生成一次私钥，之后沿用。以下命令以 PowerShell 为例，私钥路径可替换为自己的安全位置。

```powershell
$keyPath = "$env:USERPROFILE/.openidea-signing/lixuekang-openidea.key"
New-Item -ItemType Directory -Force (Split-Path $keyPath) | Out-Null
if (!(Test-Path -LiteralPath $keyPath)) { openidea-plugin keygen $keyPath }
New-Item -ItemType Directory -Force release | Out-Null
$package = "release/lixuekang.uniapp-0.2.0.oiplugin"
openidea-plugin build
if ($LASTEXITCODE -ne 0) { throw "插件构建失败" }
openidea-plugin pack . --publisher lixuekang --key $keyPath --out $package
if ($LASTEXITCODE -ne 0) { throw "签名打包失败" }
openidea-plugin check $package
if ($LASTEXITCODE -ne 0) { throw "安装包校验失败" }
$hash = (Get-FileHash $package -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $package -Leaf)" | Set-Content "$package.sha256" -Encoding ascii
```

把签名包和对应的 SHA-256 附到 GitHub 的 `v0.2.0` Release。向社区注册表提交 PR：首次添加 `publishers/lixuekang.toml`（公钥与实际 GitHub 账号），并添加 `plugins/lixuekang.uniapp.toml`（源码仓库、版本、签名包下载地址及其 SHA-256）。每次签名、改包都需要重新计算摘要。[市场收录格式与示例](https://github.com/l0ng-ai/openidea-plugins#publishing-a-plugin) · [OpenIDEA 0.1.58 插件规范](https://github.com/l0ng-ai/openidea/blob/v0.1.58/plugins/README.md)

## 许可证

插件源码使用 MIT 许可证。内置 API 帮助索引来自 DCloud 的 `@dcloudio/types` 3.4.32，使用 Apache-2.0 许可证。[许可证及第三方声明](./LICENSE)
