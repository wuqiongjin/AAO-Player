#!/usr/bin/env node
/**
 * 一键拉取真实素材、物化资源包、下载测试 BGM，并构建 Android APK。
 *
 * 用法：
 *   npm run apk:assets
 *   npm run apk:assets -- --debug
 *   npm run apk:assets -- --skip=fetch-test-bgm
 *
 * 默认构建 Release；--debug 构建 Debug。
 * 后续要增删资源步骤，直接修改 ASSET_STEPS；临时跳过可用 --skip / --only。
 */

import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, '../..');
const BUILD_SCRIPT = 'scripts/build/build-android.sh';

// 资源步骤集中在这里：要删掉某一步就删一行；要加步骤就按同样格式追加。
const ASSET_STEPS = [
  { id: 'assets-sync', label: '拉取上游真实素材', script: 'scripts/assets-sync.mjs' },
  { id: 'fetch-keysounds', label: '补齐官方 GREAT / HOLD 键音', script: 'scripts/dev/fetch-keysounds.mjs' },
  { id: 'materialize-packs', label: '物化资源包', script: 'scripts/dev/materialize-packs.mjs' },
  { id: 'fetch-test-bgm', label: '下载测试 BGM', script: 'scripts/dev/fetch-test-bgm.mjs' },
  { id: 'fetch-test-charts', label: '下载测试谱面与音频', script: 'scripts/dev/fetch-test-charts.mjs' },
];

const args = process.argv.slice(2);
const options = {
  profile: 'release',
  install: false,
  cleanPrebuild: false,
  skip: new Set(),
  only: null,
  listSteps: false,
  help: false,
};

function fail(message) {
  console.error(`ERROR: ${message}`);
  process.exit(1);
}

function usage() {
  console.log(`用法：
  npm run apk:assets -- [options]

默认：依次执行全部资源步骤，然后构建 Release APK。

选项：
  --debug                 构建 Debug APK（arm64-v8a + x86_64）
  --release               构建 Release APK（默认，arm64-v8a）
  --skip=<id,id>          临时跳过某些资源步骤
  --only=<id,id>          只执行指定资源步骤
  --install               构建后执行 adb install -r
  --clean-prebuild        构建前重新生成 android/
  --list-steps            列出当前资源步骤 id
  -h, --help              显示帮助

当前资源步骤 id：${ASSET_STEPS.map((step) => step.id).join(', ')}

示例：
  npm run apk:assets
  npm run apk:assets -- --debug
  npm run apk:assets -- --skip=fetch-test-bgm
  npm run apk:assets -- --only=assets-sync,materialize-packs
`);
}

function parseIds(value, flag) {
  const ids = value.split(',').map((id) => id.trim()).filter(Boolean);
  if (!ids.length) {
    fail(`${flag} 至少需要一个步骤 id`);
  }
  return ids;
}

function addIds(target, value, flag) {
  for (const id of parseIds(value, flag)) {
    target.add(id);
  }
}

function parseArgv() {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];

    if (arg === '--debug') {
      options.profile = 'debug';
      continue;
    }
    if (arg === '--release') {
      options.profile = 'release';
      continue;
    }
    if (arg === '--install') {
      options.install = true;
      continue;
    }
    if (arg === '--clean-prebuild') {
      options.cleanPrebuild = true;
      continue;
    }
    if (arg === '--list-steps') {
      options.listSteps = true;
      continue;
    }
    if (arg === '-h' || arg === '--help') {
      options.help = true;
      continue;
    }
    if (arg.startsWith('--skip=')) {
      addIds(options.skip, arg.slice('--skip='.length), '--skip');
      continue;
    }
    if (arg === '--skip') {
      const value = args[++i];
      if (!value) fail('--skip 后缺少步骤 id');
      addIds(options.skip, value, '--skip');
      continue;
    }
    if (arg.startsWith('--only=')) {
      options.only ??= new Set();
      addIds(options.only, arg.slice('--only='.length), '--only');
      continue;
    }
    if (arg === '--only') {
      const value = args[++i];
      if (!value) fail('--only 后缺少步骤 id');
      options.only ??= new Set();
      addIds(options.only, value, '--only');
      continue;
    }

    fail(`未知参数：${arg}\n\n${usageText()}`);
  }

  const knownIds = new Set(ASSET_STEPS.map((step) => step.id));
  for (const id of options.skip) {
    if (!knownIds.has(id)) fail(`--skip 包含未知步骤 id：${id}`);
  }
  for (const id of options.only ?? []) {
    if (!knownIds.has(id)) fail(`--only 包含未知步骤 id：${id}`);
    if (options.skip.has(id)) fail(`步骤 ${id} 同时出现在 --skip 和 --only 中`);
  }
}

function usageText() {
  return `用法：npm run apk:assets -- [options]
当前步骤：${ASSET_STEPS.map((step) => step.id).join(', ')}
完整帮助：npm run apk:assets -- --help`;
}

function runStep(label, command, stepArgs, env = process.env) {
  console.log(`\n==> ${label}`);
  console.log(`    $ ${[command, ...stepArgs].join(' ')}`);
  const started = Date.now();
  const result = spawnSync(command, stepArgs, {
    cwd: ROOT_DIR,
    env,
    stdio: 'inherit',
  });

  if (result.error) {
    fail(`${label} 启动失败：${result.error.message}`);
  }
  if (result.status !== 0) {
    const signal = result.signal ? `，信号 ${result.signal}` : '';
    fail(`${label} 失败，退出码 ${result.status}${signal}`);
  }

  const seconds = ((Date.now() - started) / 1000).toFixed(1);
  console.log(`==> ${label} 完成（${seconds}s）`);
}

parseArgv();

if (options.help) {
  usage();
  process.exit(0);
}

if (options.listSteps) {
  for (const step of ASSET_STEPS) {
    console.log(`${step.id}\t${step.label}\t${step.script}`);
  }
  process.exit(0);
}

const selectedSteps = ASSET_STEPS.filter(
  (step) => (!options.only || options.only.has(step.id)) && !options.skip.has(step.id),
);
const selectedIds = new Set(selectedSteps.map((step) => step.id));

for (const step of selectedSteps) {
  runStep(step.label, process.execPath, [step.script]);
}

const canEmbedAssets = selectedIds.has('assets-sync') && selectedIds.has('materialize-packs');

const buildEnv = { ...process.env };
if (canEmbedAssets) {
  buildEnv.AAO_EMBED_ASSETS = '1';
}

const buildArgs = [];
if (options.profile === 'debug') buildArgs.push('--debug');
if (options.install) buildArgs.push('--install');
if (options.cleanPrebuild) buildArgs.push('--clean-prebuild');

runStep(
  `构建 Android APK（${options.profile}）`,
  'bash',
  [BUILD_SCRIPT, ...buildArgs],
  buildEnv,
);

const apkName = options.profile === 'debug' ? 'AAOPlayer-debug.apk' : 'AAOPlayer-release.apk';
console.log(`\n完成：dist/${apkName}`);

if (options.profile === 'release' && canEmbedAssets) {
  console.warn('WARNING: 这是内置真实素材的本地验收包，禁止作为正式发布包分发。');
}
