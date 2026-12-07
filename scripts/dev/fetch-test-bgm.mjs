#!/usr/bin/env node
/**
 * 下载 Bestdori 真实曲目 BGM 供 `aao-audio` 真实素材单测使用（票 03 重开验收）。
 *
 * - 输出：`.local-assets/test-media/bgm/bgm001.mp3`（gitignore，仅本地/真机验证）；
 * - 测试侧优先读 `AAO_TEST_BGM`，否则读该目录下第一个 mp3/ogg/wav；
 * - 不参与运行期构建，也不经 JS Bridge 传音频字节。
 *
 * 用法：
 *   node scripts/dev/fetch-test-bgm.mjs [--force]
 */

import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const BGM_URL = 'https://bestdori.com/assets/jp/sound/bgm001_rip/bgm001.mp3';
const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '../..');
const OUT_DIR = path.join(REPO_ROOT, '.local-assets/test-media/bgm');
const OUT_FILE = path.join(OUT_DIR, 'bgm001.mp3');
const MIN_VALID_BYTES = 1_000_000;

const force = process.argv.includes('--force');

async function main() {
  if (!force) {
    try {
      const stat = await fs.stat(OUT_FILE);
      if (stat.size >= MIN_VALID_BYTES) {
        console.log(`已存在，跳过下载：${path.relative(REPO_ROOT, OUT_FILE)} (${stat.size} bytes)`);
        return;
      }
    } catch {
      // 文件不存在，继续下载。
    }
  }

  console.log(`下载 Bestdori 测试 BGM：${BGM_URL}`);
  const response = await fetch(BGM_URL);
  if (!response.ok) {
    throw new Error(`下载失败：HTTP ${response.status} ${response.statusText}`);
  }
  const contentType = response.headers.get('content-type') ?? '';
  if (!contentType.startsWith('audio/')) {
    throw new Error(`响应不是音频（content-type: ${contentType}），请检查 Bestdori 资源路径`);
  }

  const bytes = Buffer.from(await response.arrayBuffer());
  if (bytes.byteLength < MIN_VALID_BYTES) {
    throw new Error(`下载内容过小（${bytes.byteLength} bytes），疑似错误页`);
  }

  await fs.mkdir(OUT_DIR, { recursive: true });
  await fs.writeFile(OUT_FILE, bytes);
  console.log(`已保存：${path.relative(REPO_ROOT, OUT_FILE)} (${bytes.byteLength} bytes)`);
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});
