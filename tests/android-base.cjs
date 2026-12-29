// 用 HBuilderX 内置 Node 执行，参数为自定义基座 APK 和预期包名。只读文件，模拟全部 ADB 调用。
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const [apk, expected] = process.argv.slice(2)
assert(apk && expected, '用法：HBuilderX 内置 Node tests/android-base.cjs 自定义基座.apk 应用包名')
const script = fs.readFileSync(require.resolve('../src/android-devices.cjs'), 'utf8') +
  fs.readFileSync(require.resolve('../src/android-base.cjs'), 'utf8')

// 目录映射到测试 APK，不依赖本机工程结构。真实读取 ZIP、二进制清单和 AppID。
function inspect(layout, selected, installedHash) {
  let result
  const root = path.dirname(path.resolve(apk))
  const files = {
    ...fs,
    // 同时模拟两个自动查找路径存在，验证不同类型工程的查找优先级。
    existsSync(file) { return file.endsWith('android_debug.apk') || fs.existsSync(file) },
    statSync() { return fs.statSync(apk) },
    readFileSync() { return fs.readFileSync(apk) },
  }
  const adb = {
    // 验证扫描使用解析出的包名，禁止执行安装、启动等写操作。
    execFileSync(_, args) {
      if (args[0] === 'devices') return 'test device'
      if (args[3] === 'sha256sum') return installedHash + '  /data/app/test/base.apk'
      assert.equal(args.at(-1), expected)
      if (args[4] === 'list') return 'package:' + expected + '\r\n'
      assert.equal(args[4], 'path')
      return 'package:/data/app/test/base.apk\n'
    },
  }
  vm.runInNewContext(script, {
    process: { execPath: process.execPath, platform: process.platform, argv: [process.execPath, '-', root, layout, selected] },
    require: id => id === 'node:child_process' ? adb : id === 'node:fs' ? files : require(id),
    console: { log: raw => { result = JSON.parse(raw) } },
  })
  return result
}

const auto = inspect('root')
assert.equal(auto.error, undefined)
assert.equal(auto.custom.packageName, expected)
assert(auto.custom.appid)
assert(auto.custom.apk.endsWith(path.join('unpackage', 'debug', 'android_debug.apk')))
assert.equal(auto.devices[0].update, true)
const cli = inspect('cli', '', auto.custom.sha256)
assert(cli.custom.apk.endsWith(path.join('dist', 'debug', 'android_debug.apk')))
assert.equal(cli.devices[0].update, false)
assert.equal(inspect('root', path.resolve(apk)).custom.apk, path.resolve(apk))
assert.match(inspect('root', 'missing.txt').error, /APK/)
