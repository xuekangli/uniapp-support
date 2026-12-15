// 仅对显式选择了设备的 Android 运行附加此段。使用安装包自带的真机运行模块，
// 编译和同步处在同一个 Node 进程中，停止运行时无需保留另一个后台编译器。
function watchAndroid(serial, allowInstall) {
  const { execFileSync } = require('node:child_process')
  const { PushResources } = require(path.join(plugins, 'launcher/out/export/pushResources.js'))
  const adbPath = path.join(plugins, 'launcher-tools/tools/adbs', process.platform === 'win32' ? 'adb.exe' : 'adb')
  const packageName = 'io.dcloud.HBuilder'
  let session
  let syncing = false
  let pending = false

  // 每轮编译结束后将完整资源交给标准基座。连续保存时合并尚未开始的同步。
  async function sync() {
    pending = true
    if (syncing) return
    syncing = true
    try {
      while (pending) {
        pending = false
        const appid = JSON.parse(fs.readFileSync(path.join(output, 'manifest.json'), 'utf8')).id
        if (!/^[\w.-]+$/.test(appid || '')) throw Error('请在 manifest.json 中配置有效的应用标识。')
        if (allowInstall) {
          const apk = path.join(plugins, 'launcher/base/android_base.apk')
          const result = execFileSync(adbPath, ['-s', serial, 'install', '-r', apk],
            { windowsHide: true, encoding: 'utf8', timeout: 120000 })
          if (!result.includes('Success')) throw Error(result)
          allowInstall = false
        }
        // 复用已安装的 DCloud 资源同步实现，重新建立会话前先关闭旧连接。
        if (session) {
          session.connection?.close()
          await session.stopWsServer()
          await session.exit()
        }
        session = new PushResources({
          nodePath: process.execPath, adbPath, appid, uuid: serial, packageName, sourcePath: output,
          // 运行日志回到 OpenIDEA 的 Run 控制台。
          runTimeLog(log) { console.log('[Android]', log.line) },
        })
        await session.start()
      }
    } catch (error) {
      console.error('[Android] 同步失败，请检查设备和基座授权。', error.message)
    } finally {
      syncing = false
    }
  }

  // 等待编译器的成功行，避免编译报错时把上次残留的资源推送到手机上。
  const write = process.stdout.write
  let tail = ''
  process.stdout.write = function (chunk, ...args) {
    const result = write.call(this, chunk, ...args)
    const lines = (tail + String(chunk)).split(/\r?\n/)
    tail = lines.pop().slice(-256)
    for (const line of lines) {
      if (/^\s*DONE\s+Build complete\b/.test(line.replace(/\x1b\[[0-9;]*m/g, ''))) {
        setImmediate(sync)
      }
    }
    return result
  }
}
