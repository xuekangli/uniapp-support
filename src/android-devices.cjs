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
  // ADB 冷启动时，已运行的模拟器也可能短暂离线。最多等 1.5 秒，已有在线设备时也等离线设备就绪。
  let rows
  for (let attempt = 0; attempt <= 5; attempt++) {
    if (attempt) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 300)
    rows = execFileSync(adb, ['devices', '-l'], options).split(/\r?\n/)
    if (rows.some(row => /^\S+\s+device\b/.test(row)) && !rows.some(row => /^\S+\s+offline\b/.test(row))) break
  }
  // 只列出已授权设备。扫描期间某台设备断开时，保留其他可用设备。
  let error
  for (const row of rows) {
    const [udid, state] = row.trim().split(/\s+/)
    if (!udid || udid.startsWith('-')) continue
    if (state === 'unauthorized') error = '请在设备上允许 USB 调试后刷新。'
    if (state === 'offline') error ||= '设备离线，请等待设备就绪后刷新。'
    if (state !== 'device') continue
    const name = row.match(/\bmodel:(\S+)/)?.[1] || udid
    try {
      const packages = execFileSync(adb, ['-s', udid, 'shell', 'pm', 'list', 'packages', 'io.dcloud.HBuilder'], options)
      devices.push({ udid, name, installed: /^package:io\.dcloud\.HBuilder\r?$/m.test(packages) })
    } catch (failure) {
      error = failure.message
    }
  }
  console.log(JSON.stringify({ devices, base: fs.existsSync(base), error }))
} catch (error) {
  console.log(JSON.stringify({ devices: [], error: error.message }))
}
