// 每个参数都由 OpenIDEA 独立传入。只从获准的内置 Node 所在安装目录加载编译器。
const fs = require('node:fs')
const path = require('node:path')
const [version, root, target = 'uni-web', layout = 'root', device, install, custom] = process.argv.slice(1)
const plugins = path.resolve(path.dirname(process.execPath), '..')
const vue3 = version === '3'
const compiler = path.join(plugins, vue3 ? 'uniapp-cli-vite' : 'uniapp-cli')
const entry = path.join(compiler, vue3
  ? 'node_modules/@dcloudio/vite-plugin-uni/bin/uni.js'
  : 'bin/uniapp-cli.js')
const build = target.startsWith('uni-build-')
const platform = target.endsWith('-weixin') ? 'mp-weixin'
  : target.endsWith('-alipay') ? 'mp-alipay'
  : target.endsWith('-android') ? 'app-plus' : 'h5'
const input = layout === 'src' ? path.join(root, 'src') : root
const output = path.join(root, 'unpackage/dist', build ? 'build' : 'dev', platform)
if (!fs.existsSync(entry)) {
  console.error('找不到 Vue ' + version + ' 的编译器：' + entry + '。请检查 HBuilderX 安装目录及 uni-app 编译器。')
  process.exit(1)
}
if (device === 'check' && !install && typeof watchAndroid !== 'function') {
  console.log('uni-app 编译器：' + entry)
  process.exit(0)
}

// 运行保持监听，构建使用生产模式并自动退出。不同平台和模式使用独立产物目录。
Object.assign(process.env, {
  NODE_ENV: build ? 'production' : 'development',
  UNI_PLATFORM: platform,
  UNI_INPUT_DIR: input,
  UNI_OUTPUT_DIR: output,
  UNI_HBUILDERX_PLUGINS: plugins,
  UNI_CLI_CONTEXT: compiler,
  VUE_CLI_CONTEXT: compiler,
  UNI_MINIMIZE: build ? 'true' : 'false',
})
process.chdir(compiler)
console.log('[uni-app] ' + target + ' · Vue ' + version + ' · ' + input)
if (build || platform !== 'h5') console.log('[uni-app] 产物目录 ' + output)
// 支付宝开发者工具在后台启动，页面脚本的输出由模拟器控制台提供。
if (target === 'uni-alipay') {
  console.log('[uni-app] 支付宝小程序编译和监听日志显示在此处。页面 console.log 请在支付宝开发者工具的调试器中查看。')
}
// 仅选择了设备的 Android 运行会由插件附加基座同步代码。
if (target === 'uni-android') {
  if (device) {
    console.log('[Android] 目标设备 ' + device)
    watchAndroid(device, install === 'install', custom && JSON.parse(custom))
  } else {
    console.log('[Android] 仅监听编译，未同步到设备。连接设备并确认基座后请重新运行。')
  }
}
// Vue 2 从环境变量读取平台，Vue 3 的 CLI 还会从命令行重新解析平台。
process.argv = [process.execPath, entry]
if (vue3) {
  if (build) process.argv.push('build')
  process.argv.push('-p', platform === 'app-plus' ? 'app' : platform)
}
require(entry)
