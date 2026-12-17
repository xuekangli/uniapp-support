"""在独立样例中验证真实 H5 服务、样式和热更新。参数为 HBuilderX 内置 Node 路径。"""
import json
import re
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.request import urlopen

repo = Path(__file__).resolve().parents[1]
runner = (repo / 'src/standalone-h5.cjs').read_text(encoding='utf-8')
scratch = repo / '.local'
scratch.mkdir(exist_ok=True)


def fetch(url):
    """直接读取 HTTP 响应，以便检测编译结果，无需启动浏览器。"""
    with urlopen(url, timeout=3) as response:
        return response.read().decode('utf-8')


def smoke(version):
    """在中文和空格路径下运行指定版本的编译器，停止后检查同一端口。"""
    root = Path(tempfile.mkdtemp(prefix='独立 H5 Vue' + version + ' ', dir=scratch))
    page = root / 'pages/home/index.vue'
    page.parent.mkdir(parents=True)
    (root / 'pages.json').write_text('{"pages":[{"path":"pages/home/index"}]}', encoding='utf-8')
    # 单独申请空闲端口，避免误把本机其他服务占用的默认端口视为测试进程未退出。
    with socket.socket() as probe:
        probe.bind(('127.0.0.1', 0))
        http_port = probe.getsockname()[1]
    (root / 'manifest.json').write_text(json.dumps(dict(
        h5={'devServer': {'port': http_port}}, name='Smoke', appid='__UNI__A1100AA', vueVersion=version,
        sassImplementationName='node-sass' if version == '2' else 'dart-sass')), encoding='utf-8')
    (root / 'App.vue').write_text('<script>export default {}</script>', encoding='utf-8')
    main = ("import Vue from 'vue';import App from './App.vue';new Vue({...App}).$mount()"
            if version == '2' else "import {createSSRApp} from 'vue';import App from './App.vue';"
            "export function createApp(){return {app:createSSRApp(App)}}")
    (root / 'main.js').write_text(main, encoding='utf-8')
    (root / 'index.html').write_text('<div id="app"></div><script type="module" src="/main.js"></script>', encoding='utf-8')
    template = '<template><view class="marker">MARKER</view></template><style lang="scss">$tone: 37px;.marker{width:$tone;}</style>'
    page.write_text(template.replace('MARKER', 'first-marker'), encoding='utf-8')
    log = root / 'run.log'
    port = None
    with log.open('wb') as stream:
        proc = subprocess.Popen([sys.argv[1], '-e', runner, '--', version, str(root)],
                                cwd=root, stdout=stream, stderr=subprocess.STDOUT)
        try:
            for marker in ('first-marker', 'changed-marker'):
                if marker == 'changed-marker':
                    page.write_text(template.replace('MARKER', marker), encoding='utf-8')
                deadline = time.monotonic() + 60
                while proc.poll() is None and time.monotonic() < deadline:
                    lines = log.read_text(encoding='utf-8', errors='replace')
                    match = re.search(r'https?://(?:localhost|127\.0\.0\.1):(\d+)', lines)
                    if match:
                        port = int(match[1])
                        base = 'http://localhost:' + str(port)
                        try:
                            assert '<div id="app"' in fetch(base + '/')
                            if version == '3':
                                js = fetch(base + '/pages/home/index.vue')
                                style = fetch(base + '/pages/home/index.vue?vue&type=style&index=0&lang.scss')
                            else:
                                js = fetch(base + '/static/js/pages-home-index.js')
                                style = js
                            # Vue 2 的 H5 运行时会把编译后的 px 表示为 %?数值?%。
                            if marker in js and re.search(r'width:\s*(?:37px|%\?37\?%)', style):
                                break
                        except OSError:
                            pass
                    time.sleep(.5)
                else:
                    raise RuntimeError(str(log) + '\n' + log.read_text(encoding='utf-8', errors='replace')[-4000:])
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=10)
    with socket.socket() as check:
        assert check.connect_ex(('localhost', port)) != 0, '停止后端口仍在监听'
    print(f'Vue {version}: HTTP、SCSS、修改后重新编译、停止释放端口 {port} 通过', flush=True)


for vue in sys.argv[2:] or ('2', '3'):
    smoke(vue)
