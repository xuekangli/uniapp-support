// 在仓库的 .local 下生成独立测试项目。目录已存在时保留用户的修改。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const base = fileURLToPath(new URL('../.local/测试 工程/', import.meta.url));
const vue3Version = '3.0.0-5030920261208002';
const vue2Version = '2.0.2-5030920261208001';
// 生成 DCloud 同一发行版的依赖组合，避免编译器与平台包版本不匹配。
function packages(names, version) {
  return Object.fromEntries(names.map(name => ['@dcloudio/' + name, version]));
}
for (const kind of ['hbuilder', 'vue2', 'vue3']) {
  const dir = path.join(base, kind);
  if (fs.existsSync(dir)) continue;
  const source = kind === 'hbuilder' ? dir : path.join(dir, 'src');
  fs.mkdirSync(path.join(source, 'pages/home'), {recursive:true});
  // 所有示例文件由本脚本生成，避免引用已有业务项目。
  function save(name, body, folder = source) {
    fs.writeFileSync(path.join(folder,name), typeof body === 'string' ? body : JSON.stringify(body,null,2));
  }
  const v3 = kind !== 'vue2';
  save('App.vue','<script>export default { onLaunch() {} }</script>\n<style>page {padding: 16px;}</style>');
  save('pages/home/index.vue','<template><view>uni-smoke-start</view></template>');
  save('main.js', v3 ? "import {createSSRApp} from 'vue';import App from './App.vue';export function createApp(){return {app:createSSRApp(App)}}" :
    "import Vue from 'vue';import App from './App.vue';App.mpType='app';new Vue({...App}).$mount()");
  save('manifest.json',{name:'UniSmoke',appid:'__UNI__A1100AA',versionName:'1.0.0',versionCode:'100',vueVersion:v3?'3':'2','mp-weixin':{appid:'touristappid'},'app-plus':{usingComponents:true}});
  save('pages.json',{pages:[{path:'pages/home/index'}]});
  save('index.html','<!doctype html><html><head><meta charset="utf-8"></head><body><div id="app"></div><script type="module" src="/'+(kind==='hbuilder'?'':'src/')+'main.js"></script></body></html>',dir);
  if (kind==='hbuilder') continue;
  const deps = packages(['uni-app','uni-app-plus','uni-h5','uni-mp-weixin'],v3?vue3Version:vue2Version);
  const scripts={};
  for(const platform of ['h5','mp-weixin',v3?'app':'app-plus']) {
    for(const mode of ['dev','build']) {
      scripts[mode+':'+platform] = v3 ? 'uni '+(mode==='build'?'build ':'')+'-p '+platform :
        'cross-env NODE_ENV='+(mode==='build'?'production':'development')+' UNI_PLATFORM='+platform+' vue-cli-service '+(mode==='dev'&&platform==='h5'?'uni-serve':'uni-build'+(mode==='dev'?' --watch':''));
    }
  }
  if (v3) {
    save('vite.config.js',"import {defineConfig} from 'vite';import uni from '@dcloudio/vite-plugin-uni';export default defineConfig({plugins:[uni()]});",dir);
    Object.assign(deps,packages(['vite-plugin-uni','uni-components','uni-cli-shared'],vue3Version),{vite:'5.2.8',vue:'3.4.38','vue-i18n':'9.14.5'});
  } else {
    Object.assign(deps,packages(['vue-cli-plugin-uni','uni-template-compiler','webpack-uni-mp-loader','webpack-uni-pages-loader','uni-cli-shared','uni-mp-vue','uni-cli-i18n','uni-i18n','uni-migration','uni-stacktracey','vue-cli-plugin-hbuilderx','vue-cli-plugin-uni-optimize'],vue2Version),
      {'@vue/cli-service':'4.5.19','@vue/cli-plugin-babel':'4.5.19',vue:'2.6.14','vue-template-compiler':'2.6.14','cross-env':'7.0.3','copy-webpack-plugin':'5.1.2','postcss':'7.0.39','regenerator-runtime':'0.13.11','vuex':'3.6.2','vue-i18n':'8.28.2','module-alias':'2.3.5','babel-plugin-import':'1.13.8','postcss-comment':'2.0.0','@vue/composition-api':'1.7.2','@dcloudio/uni-helper-json':'*'});
    save('postcss.config.js','module.exports={plugins:[]};',dir);
    save('babel.config.js',"module.exports={presets:['@vue/cli-plugin-babel/preset']};",dir);
    fs.mkdirSync(path.join(dir,'public')); save('index.html','<!doctype html><div id="app"></div>',path.join(dir,'public'));
  }
  save('package.json',{name:'uni-smoke-'+kind,version:'0.0.1',private:true,scripts,dependencies:deps},dir);
}
console.log(base);
