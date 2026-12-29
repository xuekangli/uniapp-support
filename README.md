# Uniapp Support

<img src="./icon.svg" alt="Uniapp Support 图标" width="64" height="64">

Uniapp Support 为 OpenIDEA 提供 uni-app 项目的开发、运行和本地构建支持。支持 HBuilderX 工程以及 Vue 2、Vue 3 的 uni-app CLI 工程，可运行 H5、微信小程序、支付宝小程序和 Android。

**0.2.4 更新**　「运行 Android」支持标准和自定义调试基座，可自动查找工程 APK 或手动选择文件。插件会解析包名、核对设备上的基座，并在安装前询问。[查看更新说明](./CHANGELOG.md)

兼容基准为 OpenIDEA 0.1.58（插件 API 1.21），主要验证环境为 Windows。插件 ID 为 `lixuekang.uniapp`。

## 开始前需要什么

| 你要做什么 | 需要准备 |
| --- | --- |
| 运行或构建 HBuilderX 工程 | 安装包含对应 Vue 2 或 Vue 3 编译器的 HBuilderX，在 OpenIDEA 绑定其内置 Node。无需启动 HBuilderX 或绑定 `cli.exe`。 |
| 用项目脚本运行或构建 CLI 工程 | 安装工程指定的 Node.js 及依赖，按 `packageManager` 或锁文件授权 npm、pnpm 或 Yarn。 |
| 自动打开微信开发者工具 | 安装微信开发者工具并启用服务端口，在 OpenIDEA 授权 `run.output` 和 `process:wechat-cli`，后者指向微信开发者工具的 `cli.bat`。 |
| 自动打开支付宝开发者工具 | 安装支付宝小程序开发者工具，在 OpenIDEA 授权 `run.output` 和 `process:alipay-cli`，后者指向支付宝开发者工具的启动文件（macOS 为应用内 `Contents/MacOS/小程序开发者工具`）。本地模拟器可先尝试直接运行，提示登录时再扫码。 |
| Android 监听编译及真机运行 | 两种工程均使用 HBuilderX 内置 Node。真机同步还需配套的 App 真机运行扩展、已授权 USB 调试的 Android 手机或模拟器。 |

## 安装插件并第一次运行 H5

1. 打开 **设置 → 插件 → 插件市场**，搜索 **Uniapp Support** 并安装。已安装的用户可在插件详情的 **新功能** 标签查看当前版本的变化。
2. 如需安装指定版本，可使用本地构建的 `.oiplugin`，或从 [GitHub Releases](https://github.com/xuekangli/uniapp-support/releases) 下载已发布版本及其校验文件。在插件设置页点击齿轮，选择 **管理插件 → 从插件包文件安装…**。安装后即可使用编辑功能；首次运行 H5 时再继续后两步。
3. 打开并信任 uni-app **项目根目录**，或按下文[多项目工作区](#多项目工作区)的说明打开上级目录。对源码位于 `src/` 的 CLI 工程，打开同时包含 `package.json` 和 `src/` 的目录。进入 **设置 → 插件 → Uniapp Support → 运行环境**，保留 **当前项目的主要工具**，点 **检查所选工具**。检查通过会发送插件通知，缺少配置时会在按钮下方列出修复项。
   - 显示需要绑定时，先在“要检查或配置的工具”选择对应工具，再点同页的 **绑定所选工具…**。由 OpenIDEA 的原生权限页确认可执行文件。Windows 的 HBuilderX 工程在 **uni-app 独立编译器** 一行选择安装目录里的 `plugins/node/node.exe`。选「全局」后其他项目可复用。授权后即可点运行。
   - 检查通过使用插件通知提示；缺少配置或绑定信息时会显示在按钮下方。包管理器和固定安卓设备偏好在 **高级设置**。
4. 关闭设置，在主窗口顶部选择 **Uniapp Support · 运行 H5**，点击 ▶。根布局项目也可以点 **工具 → Uniapp Support · 运行 H5**；CLI 工程用 **运行 H5（项目脚本）** 执行项目自己的 `dev:h5`。等 Run 窗口显示编译完成，打开日志中的本地地址预览。修改页面后可在同一窗口观察重新编译，结束时点击停止。

## 配置和运行微信小程序

升级后请重新打开工程，检查开发者工具权限。如果旧运行配置提示目标已失效，请在 **编辑运行配置** 中选择需要的平台并保存。

1. 打开 **设置 → 插件 → 已安装 → Uniapp Support** 的权限页。HBuilderX 工程选中 `process:hbuilderx-node` 并绑定安装目录下的 `plugins/node/node.exe`。以前为 H5 授权过的用户可复用该绑定。
2. 若希望自动打开开发者工具，勾选 `run.output`，并把 `process:wechat-cli` 绑定到微信开发者工具目录中的 `cli.bat`（macOS 选 `cli`）。在微信开发者工具的安全设置中开启服务端口。未授权时仍可监听编译。
3. 在 **工具 → Uniapp Support：配置运行环境** 点 **检查微信运行环境**。检查通过会发送插件通知，列出编译器或项目脚本和依赖、微信 CLI、运行日志授权，并提醒确认微信开发者工具的服务端口。缺少配置时会在按钮下方列出待处理项。需要更换程序文件时，先在“要检查或配置的工具”选择对应工具，再点 **绑定所选工具…**。
4. 在顶部选择 **运行微信小程序**，CLI 工程选择 **运行微信小程序（项目脚本）**。要保存独立的运行配置，可在目标工程打开一个源文件，点 **工具 → Uniapp Support：新建微信小程序运行配置…**，核对自动填入的目标和工作目录。每次新建都会保留已有配置。
5. 插件只在本次运行首次编译成功且输出目录含 `app.json` 和 `project.config.json` 时请求打开一次。保持 Run 窗口中的进程运行，保存源码会重新编译。点停止结束监听。
6. 自动打开等待最多 5 分钟。若使用自定义脚本、输出路径或日志格式，可通过 **工具 → Uniapp Support：在微信开发者工具打开开发产物** 选择完整的产物目录，或按 Run 日志手动导入。

## 配置和运行支付宝小程序

1. 在 **设置 → 插件 → 已安装 → Uniapp Support** 的权限页勾选 `run.output`，并把 `process:alipay-cli` 绑定到支付宝小程序开发者工具的启动文件。macOS 选择 `/Applications/小程序开发者工具.app/Contents/MacOS/小程序开发者工具`。在 **工具 → Uniapp Support：配置运行环境** 点 **检查支付宝运行环境** 可以一次查看项目脚本、依赖和授权缺项；检查通过会发送插件通知，支付宝工具无法无副作用验证时显示“已授权，启动尚未验证”。
2. 在顶部选择 **运行支付宝小程序（项目脚本）** 或 **运行支付宝小程序**。CLI 工程执行项目自己的 `dev:mp-alipay`，HBuilderX 工程使用独立编译器。授权后，插件会在首次编译成功时从后台启动支付宝开发者工具，以 lite 窗口打开本次产物。内置编译默认写入 `unpackage/dist/dev/mp-alipay`，项目脚本默认写入 `dist/dev/mp-alipay`。
3. 在 OpenIDEA 底部的 **运行 → Uniapp Support · 运行支付宝小程序** 查看编译输出。保存源码后，同一窗口会显示重新编译的日志。页面脚本中的 `console.log` 请在 **支付宝开发者工具 → 调试器 → Console** 查看。
4. 如需切换平台，在顶部选择 **运行微信小程序** 或 **运行支付宝小程序**。根布局工程可直接使用内置 Node，无需添加脚本。若旧配置提示运行目标失效，请在 **编辑运行配置** 中重新选择平台并保存。
5. 微信和支付宝分别授权。未授权自动打开或工具启动失败时，编译和监听仍可继续。可按运行日志中的路径手动导入，或选择 **工具 → Uniapp Support：在支付宝开发者工具打开开发产物**。使用关联应用或需要账号的功能时，请按开发者工具提示登录。

**已安装早期 0.2.2 的用户**　如果启动支付宝后仍弹出空白终端，可从 [0.2.2 修复版](https://github.com/xuekangli/uniapp-support/releases/tag/v0.2.2-r2) 下载插件包，在插件设置中选择 **管理插件 → 从插件包文件安装…**，重新打开工程后再运行。

### 产物目录和依赖检查

微信和支付宝的项目脚本支持字面量 `UNI_OUTPUT_DIR`，包括带引号的空格路径和工程内的绝对路径。例如在 `package.json` 中设置 `"dev:mp-weixin": "cross-env UNI_OUTPUT_DIR=custom/mp-weixin uni -p mp-weixin"`。使用此示例前请确保项目已安装 `cross-env`。

- 手动打开时，微信需要 `app.json` 和 `project.config.json`，支付宝需要 `app.json` 和 `mini.project.json`。指定目录没有完整产物时，插件会提示重新编译，不会直接打开旧的 `dist/dev` 目录。如果有其他可用的内置产物，会先显示完整路径供你选择。
- 根布局工程按目标选择编译器。例如只配置支付宝脚本时，微信仍可使用内置 Node。只有使用包管理器运行当前脚本时，环境检查才要求安装项目依赖。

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
| 运行微信小程序 | 内置 Node 监听编译，首次成功后可自动打开 | 项目的 `dev:mp-weixin`，同样支持自动打开 |
| 运行支付宝小程序 | 内置 Node 监听编译，首次成功后可自动打开 | 项目的 `dev:mp-alipay`，同样支持自动打开 |
| 运行 Android | 内置 Node 监听编译，连接设备后同步到标准或自定义调试基座 | 同样使用内置 Node，从工程源码目录编译 |
| 构建 Web 静态文件 | `unpackage/dist/build/h5/` | `build:h5` |
| 构建微信小程序代码 | `unpackage/dist/build/mp-weixin/` | `build:mp-weixin` |
| 构建支付宝小程序代码 | `unpackage/dist/build/mp-alipay/` | `build:mp-alipay` |
| 构建 Android 本地资源 | `unpackage/dist/build/app-plus/` | Vue 3 常用 `build:app`，Vue 2 常用 `build:app-plus` |

**运行**持续监听，**构建**生成生产资源后退出。微信开发目录为 `unpackage/dist/dev/mp-weixin/`，CLI 工程默认为 `dist/dev/mp-weixin/`。CLI 生产构建默认写入 `dist/build/`。构建不会自动上传微信代码或部署 Web。

**Android** 的开发资源位于 `unpackage/dist/dev/app-plus/`。打开「编辑运行配置 → 运行 Android」，在「目标设备」中选择手机或模拟器后保存。设备列表可手动刷新。当前配置优先于高级设置中的默认序列号。选择「每次运行时选择」会在启动时询问，即使仅有一台设备。没有配置默认序列号时也会询问。

### 选择 Android 调试基座

1. 在 **编辑运行配置 → 运行 Android → 运行基座** 中选择 **标准调试基座** 或 **自定义调试基座**。已有配置默认使用标准基座。选择会随当前运行配置保存。
2. 自定义基座需要预先生成支持调试的 uni-app APK。普通工程优先查找 `unpackage/debug/android_debug.apk`，CLI 工程优先查找 `dist/debug/android_debug.apk`。首选路径不存在时会检查另一处。多项目时根据当前工作目录定位工程。
3. 使用 **选择文件…** 可指定其他路径。点击 **自动查找** 可取消路径指定。请核对显示的应用包名，悬停可查看基座 AppID。仅选择可信 APK。手选路径会保存在运行配置中，共享项目配置时请留意本机路径。
4. 运行前重新扫描设备并读取基座。设备上已安装同一 APK 时直接复用。缺少基座、同包名应用与所选文件不一致或无法核实文件时会询问是否安装。覆盖安装可能影响现有应用，插件不会主动卸载。跳过安装时只监听编译。
5. 首次编译成功后，插件通过 HBuilderX 自带的 ADB 和真机运行模块启动所选基座。保存源码后自动重新同步资源，基座返回的日志显示在运行窗口。修改原生插件后请重新制作自定义基座，再运行。

已指定的设备断开时请重新选择。未指定设备且没有可用设备时仍可监听编译，连接后请重新运行。**构建 Android 本地资源** 不扫描设备或读取基座，生成 APK 还需原生打包或云打包。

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
| 出现 <code>the plugin that detected this configuration is no longer enabled</code> | 确认插件已启用。旧版在重新授权后可能丢失自动检测的入口。安装修复版后重新打开工程，重新选择运行目标。CLI 工程选带「项目脚本」的目标，微信也可通过工具菜单新建配置。 |
| 顶部没有 uni-app 运行配置 | 多项目工作区请按上文添加配置并指定工作目录。先在工具菜单检查当前项目的运行环境并绑定对应程序。HBuilderX 工程根目录应有 `pages.json`、`manifest.json` 和 `App.vue` 或 `App.nvue`；常规 CLI 工程在 `src/` 下有这两个 JSON 文件。 |
| 提示未打开 HBuilderX 或要求执行 `cli open` | 检查已启用的插件是否为 0.2.2 或更高版本，重新选择当前版本的运行配置，确认内置 Node 授权有效。 |
| CLI 提示缺少依赖或运行脚本 | 缺依赖时在含 `package.json` 的目录执行 `npm install`、`pnpm install` 或 `yarn install`。缺脚本时，对照上表检查 `package.json` 的 `scripts` 是否包含该目标。 |
| 微信能编译，但开发者工具没有打开 | 核对 `run.output` 和 `process:wechat-cli` 授权、服务端口、登录状态及终端提示。也可直接导入开发产物目录。 |
| Android 找不到设备 | 确认模拟器已启动或手机已允许 USB 调试，在「运行 Android」中点「刷新」。若已固定设备，请检查当前配置和高级设置中的默认序列号。 |
| 自定义基座检查失败 | 确认选择了包含调试入口的自定义基座 APK，并在生成后刷新。手选路径失效时请重新选择，或点「自动查找」。APK 读取需 HBuilderX 的 Vue 3 编译器、安全打包或 UTS 扩展之一提供 `adm-zip`。 |

## 插件权限

| 权限 | 用途及 Windows 配置 |
| --- | --- |
| `project.read` | 识别项目、读取脚本与清单，查找页面、组件及符号声明，识别 uni API 的使用位置。 |
| `process:hbuilderx-node` | 使用内置 Node 运行 Vue 2 / Vue 3 编译器和 Sass 扩展。运行 Android 时还会使用同一安装的 ADB 和真机模块检查设备、读取自定义 APK 信息、同步资源并启动所选基座。 |
| `run.output` | 可选。宿主提供受信任工程的运行和调试输出。插件仅在等待微信首次编译时订阅，按工作区及运行编号识别完成提示，成功、退出或超时后取消订阅，不写入磁盘或上传。 |
| `process:npm`、`process:pnpm`、`process:yarn` | 按工程的 `packageManager` 或锁文件调用已有脚本；只需授权实际使用的工具。Windows 可选择对应的 `.cmd`。先在工程根目录安装项目依赖。 |
| `process:wechat-cli` | 首次编译后自动打开或使用工具菜单打开微信工程，Windows 绑定微信开发者工具目录的 `cli.bat`。 |
| `process:alipay-cli` | 首次编译后自动打开或使用工具菜单打开支付宝工程，绑定支付宝小程序开发者工具的启动文件。 |

插件按参数数组调用工具，外部程序会运行项目自身的构建代码。工具升级后 OpenIDEA 可能要求重新核准可执行文件。网络访问与编译器的账号要求由外部工具管理。

## 开发与验证

安装 Rust 工具链后，在仓库根目录添加编译目标、安装匹配版本的 OpenIDEA CLI，再测试和打包：

```sh
rustup target add wasm32-wasip2
cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.58 ide-host --bin openidea-plugin
cargo test --locked
openidea-plugin build
openidea-plugin pack . --out dist/lixuekang.uniapp-0.2.4.oiplugin
openidea-plugin check dist/lixuekang.uniapp-0.2.4.oiplugin
```

需要更新悬停资料时，可在插件仓库执行 `npm install --prefix .local/api-metadata --ignore-scripts --legacy-peer-deps typescript@5.9.3 @dcloudio/types@3.4.32`，再执行 `node scripts/generate-api-docs.cjs`。生成的索引随源码提交，正常构建和使用插件都无需执行此步骤。

通过 `python tests/standalone-h5.py "<HBuilderX 安装目录>/plugins/node/node.exe"` 可直接验证两个 Vue 版本的 H5 编译、SCSS、热更新与停止。用相同参数执行 `tests/standalone-targets.py` 可验证微信、支付宝、Android 资源监听与四种生产构建。测试工程位于 `.local/`，不会安装手机基座。

以上命令会在 `dist/` 下生成可从磁盘安装的本地测试包。开发时也可执行 `openidea-plugin link`，在设置的插件页重新扫描。执行 `node tests/make-fixtures.mjs` 会在 `.local/测试 工程/` 中生成 HBuilderX、Vue 2 CLI 和 Vue 3 CLI 示例。Vue 2 示例使用 `npm install --legacy-peer-deps`，Vue 3 示例使用 `npm install`。测试账号相关的发行或 Android 真机启动时，请使用自己的测试 AppID 和设备。

## GitHub Release 与 OpenIDEA 市场

插件源码使用 MIT 许可证，API 帮助索引的授权见文末。源码托管在 [xuekangli/uniapp-support](https://github.com/xuekangli/uniapp-support)，发布者命名空间为 `lixuekang`。首次发布在仓库外生成一次私钥，之后沿用。以下命令以 PowerShell 为例，私钥路径可替换为自己的安全位置。

```powershell
$keyPath = "$env:USERPROFILE/.openidea-signing/lixuekang-openidea.key"
New-Item -ItemType Directory -Force (Split-Path $keyPath) | Out-Null
if (!(Test-Path -LiteralPath $keyPath)) { openidea-plugin keygen $keyPath }
New-Item -ItemType Directory -Force release | Out-Null
$package = "release/lixuekang.uniapp-0.2.4.oiplugin"
openidea-plugin build
if ($LASTEXITCODE -ne 0) { throw "插件构建失败" }
openidea-plugin pack . --publisher lixuekang --key $keyPath --out $package
if ($LASTEXITCODE -ne 0) { throw "签名打包失败" }
openidea-plugin check $package
if ($LASTEXITCODE -ne 0) { throw "安装包校验失败" }
$hash = (Get-FileHash $package -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $package -Leaf)" | Set-Content "$package.sha256" -Encoding ascii
```

把签名包和对应的 SHA-256 附到 GitHub 的 `v0.2.4` Release。向社区注册表提交 PR：首次添加 `publishers/lixuekang.toml`（公钥与实际 GitHub 账号），并添加 `plugins/lixuekang.uniapp.toml`（源码仓库、版本、签名包下载地址及其 SHA-256）。每次签名、改包都需要重新计算摘要。[市场收录格式与示例](https://github.com/l0ng-ai/openidea-plugins#publishing-a-plugin) · [OpenIDEA 0.1.58 插件规范](https://github.com/l0ng-ai/openidea/blob/v0.1.58/plugins/README.md)

## 许可证

插件源码使用 MIT 许可证。内置 API 帮助索引来自 DCloud 的 `@dcloudio/types` 3.4.32，使用 Apache-2.0 许可证。[许可证及第三方声明](./LICENSE)
