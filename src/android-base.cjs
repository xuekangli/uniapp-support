
// 仅在自定义基座扫描时调用。复用 HBuilderX 内置的 ZIP 库，不从工程加载可执行模块。
function readCustomBase(root, layout, selected) {
  const dirs = layout === 'cli' ? ['dist', 'unpackage'] : ['unpackage', 'dist']
  const candidates = dirs.map(dir => path.join(root, dir, 'debug', 'android_debug.apk'))
  const apk = selected ? path.resolve(root, selected) : candidates.find(file => fs.existsSync(file))
  if (!apk) throw Error('未找到自定义基座，请生成 ' + dirs[0] + '/debug/android_debug.apk 或选择 APK。')
  if (!/\.apk$/i.test(apk) || !fs.existsSync(apk) || !fs.statSync(apk).isFile()) {
    throw Error('找不到有效的基座 APK，请重新选择：' + apk)
  }
  const zipModule = ['uniapp-cli-vite', 'app-safe-pack', 'uniapp-uts-v1']
    .map(dir => path.join(plugins, dir, 'node_modules/adm-zip')).find(dir => fs.existsSync(dir))
  if (!zipModule) throw Error('找不到 APK 读取组件，请安装 HBuilderX 的 Vue 3 编译器或安全打包扩展。')
  const Zip = require(zipModule)
  const bytes = fs.readFileSync(apk)
  const archive = new Zip(bytes)
  // 只读取两份清单，不解压项目提供的文件到磁盘。
  function manifest(name) {
    const entry = archive.getEntry(name)
    if (!entry || entry.header.size > 4 * 1024 * 1024) throw Error('缺少或无法读取 ' + name)
    return entry.getData()
  }
  const control = manifest('assets/data/dcloud_control.xml').toString('utf8')
  const appid = control.match(/<app\b[^>]*\bappid\s*=\s*["']([\w.-]+)["']/)?.[1]
  if (!appid || /\bsyncDebug\s*=\s*["']false["']/.test(control)) throw Error('请使用支持调试的 uni-app 自定义基座。')
  const packageName = androidPackage(manifest('AndroidManifest.xml'))
  if (packageName === 'io.dcloud.HBuilder' && appid === 'HBuilder') throw Error('所选文件是标准基座，请切换到标准基座。')
  const sha256 = require('node:crypto').createHash('sha256').update(bytes).digest('hex')
  return { apk, packageName, appid, sha256 }
}

// APK 清单为 Android 二进制 XML。按元素和属性索引读包名，避免误取权限、组件或其他包名。
function androidPackage(xml) {
  const invalid = () => { throw Error('AndroidManifest.xml 格式无效或未声明调试入口。') }
  if (xml.readUInt16LE(0) !== 3 || xml.readUInt32LE(4) !== xml.length) invalid()
  let pool, packageName, debugActivity = false
  // 字符串池的 UTF-8 条目先记录字符数，再记录字节数；UTF-16 条目记录代码单元数。
  function stringAt(index) {
    if (!pool || index >= pool.readUInt32LE(8)) invalid()
    const utf8 = pool.readUInt32LE(16) & 0x100
    let pos = pool.readUInt32LE(20) + pool.readUInt32LE(pool.readUInt16LE(2) + index * 4)
    if (utf8) pos += pool.readUInt8(pos) & 0x80 ? 2 : 1
    let size = utf8 ? pool.readUInt8(pos) : pool.readUInt16LE(pos)
    pos += utf8 ? 1 : 2
    if (utf8 && size & 0x80) size = (size & 127) * 256 + pool.readUInt8(pos++)
    if (!utf8 && size & 0x8000) {
      size = (size & 32767) * 65536 + pool.readUInt16LE(pos)
      pos += 2
    }
    const end = pos + size * (utf8 ? 1 : 2)
    if (end > pool.length) invalid()
    return pool.toString(utf8 ? 'utf8' : 'utf16le', pos, end)
  }
  for (let pos = xml.readUInt16LE(2); pos < xml.length;) {
    const type = xml.readUInt16LE(pos)
    const header = xml.readUInt16LE(pos + 2)
    const size = xml.readUInt32LE(pos + 4)
    if (header < 8 || size < header || pos + size > xml.length) invalid()
    if (type === 1) pool = xml.subarray(pos, pos + size)
    // RES_XML_START_ELEMENT_TYPE，属性值使用 Res_value 中的字符串索引。
    if (type === 0x102) {
      const ext = pos + header
      const tag = stringAt(xml.readUInt32LE(ext + 4))
      const start = ext + xml.readUInt16LE(ext + 8)
      const stride = xml.readUInt16LE(ext + 10)
      const count = xml.readUInt16LE(ext + 12)
      if (stride < 20 || start + count * stride > pos + size) invalid()
      for (let i = 0; i < count; i++) {
        const attr = start + i * stride
        if (xml[attr + 15] !== 3) continue
        const name = stringAt(xml.readUInt32LE(attr + 4))
        if (tag === 'manifest' && name === 'package' && xml.readUInt32LE(attr) === 0xffffffff) {
          packageName = stringAt(xml.readUInt32LE(attr + 16))
        }
        if (tag === 'activity' && name === 'name' && stringAt(xml.readUInt32LE(attr + 16)) === 'io.dcloud.debug.PullDebugActivity') {
          debugActivity = true
        }
      }
    }
    pos += size
  }
  if (!debugActivity || !/^[A-Za-z]\w*(?:\.[A-Za-z]\w*)+$/.test(packageName || '')) invalid()
  return packageName
}
