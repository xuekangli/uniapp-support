// 仅对显式选择了设备的 Android 运行附加此段。使用安装包自带的真机运行模块，
// 编译和同步处在同一个 Node 进程中，停止运行时无需保留另一个后台编译器。
function watchAndroid(serial, allowInstall, custom) {
  const { execFileSync } = require('node:child_process')
  const { PushResources } = require(path.join(plugins, 'launcher/out/export/pushResources.js'))
  const adbPath = path.join(plugins, 'launcher-tools/tools/adbs', process.platform === 'win32' ? 'adb.exe' : 'adb')
  const packageName = custom?.packageName || 'io.dcloud.HBuilder'
  console.log('[Android] ' + (custom ? '自定义基座 ' : '标准基座 ') + packageName)
  let session
  let syncing = false
  let pending = false

  // 每轮编译结束后将完整资源交给所选基座。连续保存时合并尚未开始的同步。
  async function sync() {
    pending = true
    if (syncing) return
    syncing = true
    try {
      while (pending) {
        pending = false
        // 自定义基座以 APK 内的应用标识启动，与 HBuilderX 的调试入口保持一致。
        const appid = custom?.appid || JSON.parse(fs.readFileSync(path.join(output, 'manifest.json'), 'utf8')).id
        if (!/^[\w.-]+$/.test(appid || '')) throw Error('请在 manifest.json 中配置有效的应用标识。')
        if (allowInstall) {
          const apk = custom?.apk || path.join(plugins, 'launcher/base/android_base.apk')
          // 编译期间文件可能被重新打包，不能安装与用户确认时不同的 APK。
          if (custom && require('node:crypto').createHash('sha256').update(fs.readFileSync(apk)).digest('hex') !== custom.sha256) {
            throw Error('自定义基座已变更，请重新运行并确认安装。')
          }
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
          nodePath: process.execPath, adbPath, appid, uuid: serial, packageName, customBase: !!custom, sourcePath: output,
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
