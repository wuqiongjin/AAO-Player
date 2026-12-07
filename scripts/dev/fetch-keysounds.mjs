#!/usr/bin/env node
/**
 * 开发期补齐官方 tapseskin 键音：
 * - `great.mp3`：GREAT 判定音；
 * - `good.mp3`：GOOD 判定音；
 * - `SE_RHYTHM_TAP_LONG.mp3`：长条按住循环音（HOLD）。
 *
 * 这些文件已收录进素材仓（AAO-Editor-Assets-Mirror）；本脚本保留为旧快照 /
 * 离线环境的兜底与手动刷新入口。输出到 `.local-assets/src/assets/audio/keysounds/<skin>/`
 * （gitignore），之后由 `node scripts/dev/materialize-packs.mjs` 打进 keysound 包。
 *
 * 用法：
 *   node scripts/dev/fetch-keysounds.mjs          # 已存在则跳过
 *   node scripts/dev/fetch-keysounds.mjs --force  # 重新下载
 *
 * 只属于工具链；运行时不依赖网络，也不把音频写进仓库。
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '../..');
const OUT_ROOT = path.join(REPO_ROOT, '.local-assets/src/assets/audio/keysounds');

const SERVER = 'jp';
const SKINS = ['skin00', 'skin01', 'skin02', 'skin03'];
const FILES = ['great.mp3', 'good.mp3', 'SE_RHYTHM_TAP_LONG.mp3'];

const FORCE = process.argv.includes('--force');

function urlFor(skin, file) {
  return `https://bestdori.com/assets/${SERVER}/sound/tapseskin/${skin}_rip/${file}`;
}

async function download(skin, file) {
  const dir = path.join(OUT_ROOT, skin);
  const target = path.join(dir, file);
  if (!FORCE && fs.existsSync(target) && fs.statSync(target).size > 0) {
    console.log(`[skip] ${skin}/${file}`);
    return;
  }
  fs.mkdirSync(dir, { recursive: true });
  const url = urlFor(skin, file);
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`${url} -> HTTP ${response.status}`);
  }
  const contentType = response.headers.get('content-type') ?? '';
  if (!contentType.startsWith('audio/')) {
    throw new Error(`${url} -> 非音频响应（${contentType}）`);
  }
  const bytes = Buffer.from(await response.arrayBuffer());
  fs.writeFileSync(target, bytes);
  console.log(`[ok] ${skin}/${file} (${bytes.length} bytes)`);
}

for (const skin of SKINS) {
  for (const file of FILES) {
    await download(skin, file);
  }
  const holdFile = path.join(OUT_ROOT, skin, 'SE_RHYTHM_TAP_LONG.mp3');
  if (fs.existsSync(holdFile)) {
    const raw = fs.readFileSync(holdFile);
    const compressed = zlib.deflateSync(raw, { level: 6 }).length;
    if (raw.length === 0 || compressed / raw.length < 0.5) {
      console.log(`[warn] ${skin}/SE_RHYTHM_TAP_LONG.mp3 官方为数字静音；物化时会回退到 skin00。`);
    }
  }
}
console.log('==> 官方键音补齐完成；接下来运行 node scripts/dev/materialize-packs.mjs');
