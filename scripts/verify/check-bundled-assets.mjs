#!/usr/bin/env node
/**
 * 构建产物闸门（票 13）：对 APK / IPA 做 `unzip -l`，断言内置素材目录 `aao-packs/`
 * 是否按预期存在。
 *
 * 用法：
 *   AAO_EMBED_ASSETS=1 node scripts/verify/check-bundled-assets.mjs dist/AAOPlayer-debug.apk
 *   node scripts/verify/check-bundled-assets.mjs dist/AAOPlayer-release.apk          # 断言不存在
 *   node scripts/verify/check-bundled-assets.mjs <artifact> --expect yes|no          # 显式覆盖
 *
 * 说明：未开启 AAO_EMBED_ASSETS 的 release 产物必须不含 `aao-packs/`；开启时必须含
 * `aao-packs/_bundle-version.txt`，供原生首次启动复制时比对版本。
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';

const args = process.argv.slice(2);
const expectIndex = args.indexOf('--expect');
const explicitExpect = expectIndex >= 0 ? args[expectIndex + 1] : undefined;
const nonArtifactArgs = new Set(explicitExpect === undefined ? [] : [explicitExpect]);
const artifact = args.find((arg) => !arg.startsWith('--') && !nonArtifactArgs.has(arg));

function usage(message) {
  if (message) {
    console.error(`ERROR: ${message}`);
  }
  console.error(
    '用法: node scripts/verify/check-bundled-assets.mjs <apk|ipa> [--expect yes|no]（缺省读 AAO_EMBED_ASSETS）',
  );
  process.exit(2);
}

if (!artifact) {
  usage('缺少 APK / IPA 路径');
}
if (!fs.existsSync(artifact)) {
  usage(`产物不存在：${artifact}`);
}

const expect = explicitExpect ?? (process.env.AAO_EMBED_ASSETS === '1' ? 'yes' : 'no');
if (expect !== 'yes' && expect !== 'no') {
  usage(`--expect 只接受 yes / no，收到：${expect}`);
}

let listing;
try {
  listing = execFileSync('unzip', ['-l', artifact], { encoding: 'utf8' });
} catch (error) {
  console.error(`ERROR: 无法执行 unzip -l（${error instanceof Error ? error.message : String(error)}）`);
  process.exit(1);
}

const packEntries = listing
  .split('\n')
  .map((line) => line.trim())
  .filter((line) => /(?:^|\s)aao-packs\//.test(line) || /\/aao-packs\//.test(line));
const hasVersion = packEntries.some((line) => line.includes('aao-packs/_bundle-version.txt'));

if (expect === 'yes') {
  if (packEntries.length === 0) {
    console.error(`FAIL: ${artifact} 缺少 aao-packs/（AAO_EMBED_ASSETS=1 时必须内置素材）`);
    process.exit(1);
  }
  if (!hasVersion) {
    console.error(`FAIL: ${artifact} 含 aao-packs/ 但缺少 _bundle-version.txt`);
    process.exit(1);
  }
  console.log(`PASS: ${artifact} 含 aao-packs/（${packEntries.length} 项，版本标记存在）`);
  process.exit(0);
}

if (packEntries.length > 0) {
  console.error(
    `FAIL: ${artifact} 含 aao-packs/（${packEntries.length} 项），未开启 AAO_EMBED_ASSETS 的产物不得内置素材`,
  );
  process.exit(1);
}
console.log(`PASS: ${artifact} 不含 aao-packs/`);
