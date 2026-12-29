// 用真实扫描脚本验证 ADB 冷启动、离线设备和查询中途断开，不需要连接手机。
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const source = fs.readFileSync(require.resolve('../src/android-devices.cjs'), 'utf8')

// 按顺序提供 ADB 输出，记录扫描次数与等待时间，断言仅对已授权设备检查基座。
function scan(...lists) {
  let calls = 0, delay = 0, result
  const queries = []
  const mocks = {
    'node:fs': { existsSync: () => true },
    'node:path': require('node:path'),
    'node:child_process': {
      // 断开的设备不应导致整批扫描失败。
      execFileSync(_, args) {
        if (args[0] === 'devices') return lists[Math.min(calls++, lists.length - 1)]
        queries.push(args[1])
        if (args[1] === 'gone') throw Error('device disconnected')
        return 'package:io.dcloud.HBuilder\r\n'
      },
    },
  }
  vm.runInNewContext(source, {
    process, require: id => mocks[id],
    console: { log: raw => { result = JSON.parse(raw) } },
    Atomics: { wait: (_, index, value, ms) => { delay += ms } },
  })
  return { calls, delay, queries, result }
}

const online = 'emulator-5554 device model:DCO_AL00'
const cold = scan('', 'emulator-5554 offline', online)
assert.equal(cold.calls, 3)
assert.equal(cold.delay, 600)
assert.deepEqual(cold.result.devices, [{ udid: 'emulator-5554', name: 'DCO_AL00', installed: true }])
const mixed = scan(online + '\ngone device\nphone unauthorized')
assert.equal(mixed.calls, 1)
assert.deepEqual(mixed.queries, ['emulator-5554', 'gone'])
assert.deepEqual(mixed.result.devices, cold.result.devices)
const offline = scan('phone offline')
assert.equal(offline.delay, 1500)
assert.deepEqual(offline.queries, [])
assert.match(offline.result.error, /离线/)
