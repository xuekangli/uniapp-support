// OpenIDEA 以参数数组调用获准的 HBuilderX 内置 Node。项目路径和模式独立传参。
const fs = require('node:fs')
const path = require('node:path')
const [version, root, mode] = process.argv.slice(1)
const plugins = path.resolve(path.dirname(process.execPath), '..')
const vue3 = version === '3'
const compiler = path.join(plugins, vue3 ? 'uniapp-cli-vite' : 'uniapp-cli')
const entry = path.join(compiler, vue3
  ? 'node_modules/@dcloudio/vite-plugin-uni/bin/uni.js'
  : 'bin/uniapp-cli.js')

if (!fs.existsSync(entry)) {
  console.error('找不到 Vue ' + version + ' 的 H5 编译器：' + entry +
    '。请在运行环境中选择 HBuilderX 安装目录内 plugins/node/node.exe（macOS 为 node），并确认已安装对应编译器。')
  process.exit(1)
}
if (mode === 'check') {
  console.log('H5 编译器：' + entry)
  process.exit(0)
}

// 使用与 HBuilderX 相同的工程根目录与编译器依赖；Sass 等扩展也从该安装读取。
Object.assign(process.env, {
  NODE_ENV: 'development',
  UNI_PLATFORM: 'h5',
  UNI_INPUT_DIR: root,
  UNI_OUTPUT_DIR: path.join(root, 'unpackage/dist/dev/h5'),
  UNI_HBUILDERX_PLUGINS: plugins,
  UNI_CLI_CONTEXT: compiler,
  VUE_CLI_CONTEXT: compiler,
})
process.chdir(compiler)
// 在当前 Node 进程内运行，OpenIDEA 停止此进程时即释放开发服务端口。
process.argv = [process.execPath, entry]
require(entry)
