"""用真正的内置 Node 测试两个编译器的微信、支付宝、Android 监听及四个生产构建。"""
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
runner = (repo / 'src/standalone-h5.cjs').read_text('utf-8')
scratch = repo / '.local'
scratch.mkdir(exist_ok=True)


def smoke(version, target):
    """每种目标使用新工程，检查编译输出及监听时第二次写入的标记。"""
    root = Path(tempfile.mkdtemp(dir=scratch, prefix=f'独立 {target} Vue{version} '))
    page = root / 'pages/home/index.vue'
    page.parent.mkdir(parents=True)
    (root / 'pages.json').write_text('{"pages":[{"path":"pages/home/index"}]}', 'utf-8')
    manifest = dict(name='UniSmoke', appid='__UNI__A1100AA', versionName='1.0.0',
                    versionCode='100', vueVersion=version)
    manifest['mp-weixin'] = {'appid': 'touristappid'}
    manifest['mp-alipay'] = {}
    manifest['app-plus'] = {'usingComponents': True}
    (root / 'manifest.json').write_text(json.dumps(manifest), 'utf-8')
    (root / 'App.vue').write_text('<script>export default {}</script>', 'utf-8')
    main = ("import Vue from 'vue';import App from './App.vue';App.mpType='app';new Vue({...App}).$mount()"
            if version == '2' else "import {createSSRApp} from 'vue';import App from './App.vue';"
            "export function createApp(){return {app:createSSRApp(App)}}")
    (root / 'main.js').write_text(main, 'utf-8')
    (root / 'index.html').write_text('<div id="app"></div><script type="module" src="/main.js"></script>', 'utf-8')
    page.write_text('<template><view>first-marker</view></template>', 'utf-8')
    build = target.startswith('uni-build-')
    platform = {'web': 'h5', 'weixin': 'mp-weixin', 'alipay': 'mp-alipay', 'android': 'app-plus'}[target.split('-')[-1]]
    out = root / 'unpackage/dist' / ('build' if build else 'dev') / platform
    required = {'h5': ['index.html'], 'mp-weixin': ['app.json', 'app.js', 'project.config.json', 'pages/home/index.wxml'],
                'mp-alipay': ['app.json', 'app.js', 'mini.project.json', 'pages/home/index.axml'],
                'app-plus': ['manifest.json', 'app-service.js']}[platform]
    log = root / 'run.log'
    with log.open('wb') as stream:
        proc = subprocess.Popen([sys.argv[1], '-e', runner, '--', version, str(root), target, 'root'],
                                cwd=root, stdout=stream, stderr=subprocess.STDOUT)
        try:
            if build:
                assert proc.wait(timeout=100) == 0
            for marker in ([b'first-marker'] if build else [b'first-marker', b'changed-marker']):
                if marker == b'changed-marker':
                    time.sleep(1)
                    page.write_text('<template><view>changed-marker</view></template>', 'utf-8')
                deadline = time.monotonic() + 65
                while True:
                    if all((out / f).is_file() for f in required) and any(
                            marker in f.read_bytes() for f in out.rglob('*') if f.suffix in ['.js', '.wxml', '.axml']):
                        break
                    if proc.poll() is not None or time.monotonic() > deadline:
                        raise AssertionError('missing output or marker')
                    time.sleep(.5)
                if not build:
                    assert proc.poll() is None
            print('OK', version, target, root, flush=True)
        except Exception:
            print('FAIL', version, target, log, log.read_text('utf-8', errors='replace')[-1800:], flush=True)
            raise
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=10)


if __name__ == '__main__':
    failed = []
    for v in ('2', '3'):
        for t in sys.argv[2:] or ['uni-weixin', 'uni-alipay', 'uni-android', 'uni-build-web',
                                  'uni-build-weixin', 'uni-build-alipay', 'uni-build-android']:
            try:
                smoke(v, t)
            except Exception as error:
                failed.append((v, t, str(error)))
    if failed:
        raise SystemExit(str(failed))
