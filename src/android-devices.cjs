// 在用户已选的 HBuilderX 安装中定位配套 ADB。没有真机工具时也允许独立编译。
const path = require('node:path')
const fs = require('node:fs')
const { execFileSync } = require('node:child_process')
const plugins = path.resolve(path.dirname(process.execPath), '..')
const adb = path.join(plugins, 'launcher-tools/tools/adbs', process.platform === 'win32' ? 'adb.exe' : 'adb')
const launcher = path.join(plugins, 'launcher/out/export/pushResources.js')
const base = path.join(plugins, 'launcher/base/android_base.apk')
const devices = []
try {
  if (!fs.existsSync(adb) || !fs.existsSync(launcher)) throw Error('请安装 HBuilderX 的 App 真机运行扩展。')
  const options = { encoding: 'utf8', windowsHide: true, timeout: 6000 }
  // 仅接受 ADB 标记为 device 的设备，排除未授权、离线和模拟器启动中状态。
  for (const row of execFileSync(adb, ['devices', '-l'], options).split(/\r?\n/)) {
    const [udid, state] = row.trim().split(/\s+/)
    if (state !== 'device' || !udid || udid.startsWith('-')) continue
    const name = row.match(/\bmodel:(\S+)/)?.[1] || udid
    const packages = execFileSync(adb, ['-s', udid, 'shell', 'pm', 'list', 'packages', 'io.dcloud.HBuilder'], options)
    devices.push({ udid, name, installed: /^package:io\.dcloud\.HBuilder\r?$/m.test(packages) })
  }
  console.log(JSON.stringify({ devices, base: fs.existsSync(base) }))
} catch (error) {
  console.log(JSON.stringify({ devices: [], error: error.message }))
}
