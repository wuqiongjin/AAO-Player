#!/usr/bin/env node
/**
 * 下载开发期真机验收用的真实 Bestdori 谱面与音频（票 04 定案 Q3）：
 *
 * - 压测谱：社区谱 `150030`（*Retribution ~ Cycle of Redemption ~*，Lv.35，含自定义音频，
 *   覆盖密集单键/方向键/滑条/SP/变速折返，除越界轨外全覆盖）；
 * - 官谱对照：曲目 1 Expert（与 `.local-assets/test-media/bgm/bgm001.mp3` 配套）。
 *
 * 输出全部落在 `.local-assets/test-media/`（gitignore；仅 Debug 或 `AAO_EMBED_ASSETS=1` 时嵌入，
 * 未开该开关的正式 Release 由 `check-bundled-assets` 闸门拦死）。
 *
 * 用法：
 *   node scripts/dev/fetch-test-charts.mjs [--force]
 */

import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '../..');
const CHARTS_DIR = path.join(REPO_ROOT, '.local-assets/test-media/charts');
const BGM_DIR = path.join(REPO_ROOT, '.local-assets/test-media/bgm');

const COMMUNITY_POST_ID = 150030;
const COMMUNITY_POST_URL = `https://bestdori.com/api/post/details?id=${COMMUNITY_POST_ID}`;
const OFFICIAL_CHART_URL = 'https://bestdori.com/api/charts/1/expert.json';
const MIN_AUDIO_BYTES = 1_000_000;

const force = process.argv.includes('--force');

async function fileReady(filePath, minBytes) {
  if (force) return false;
  try {
    const stat = await fs.stat(filePath);
    return stat.size >= minBytes;
  } catch {
    return false;
  }
}

async function fetchJson(url) {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`拉取失败 ${url}: HTTP ${res.status} ${res.statusText}`);
  }
  return res.json();
}

async function downloadFile(url, outFile, minBytes, label) {
  if (await fileReady(outFile, minBytes)) {
    const stat = await fs.stat(outFile);
    console.log(`已存在，跳过：${path.relative(REPO_ROOT, outFile)} (${stat.size} bytes)`);
    return;
  }
  console.log(`下载 ${label}：${url}`);
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`下载失败 ${url}: HTTP ${res.status} ${res.statusText}`);
  }
  const bytes = Buffer.from(await res.arrayBuffer());
  if (bytes.byteLength < minBytes) {
    throw new Error(`下载内容过小（${bytes.byteLength} bytes），疑似错误页：${url}`);
  }
  await fs.mkdir(path.dirname(outFile), { recursive: true });
  await fs.writeFile(outFile, bytes);
  console.log(`已保存：${path.relative(REPO_ROOT, outFile)} (${bytes.byteLength} bytes)`);
}

async function ensureCommunity150030() {
  const chartFile = path.join(CHARTS_DIR, `${COMMUNITY_POST_ID}.json`);
  const bgmFile = path.join(BGM_DIR, `${COMMUNITY_POST_ID}.mp3`);
  const needChart = !(await fileReady(chartFile, 1024));
  const needBgm = !(await fileReady(bgmFile, MIN_AUDIO_BYTES));
  if (!needChart && !needBgm) {
    console.log(`已存在，跳过社区谱 ${COMMUNITY_POST_ID} 及其音频`);
    return;
  }

  console.log(`拉取社区谱 ${COMMUNITY_POST_ID} 详情：${COMMUNITY_POST_URL}`);
  const payload = await fetchJson(COMMUNITY_POST_URL);
  const post = payload?.post;
  if (!post || !Array.isArray(post.chart)) {
    throw new Error(`社区谱 ${COMMUNITY_POST_ID} 响应缺少 post.chart`);
  }

  if (needChart) {
    await fs.mkdir(CHARTS_DIR, { recursive: true });
    const raw = JSON.stringify(post.chart);
    await fs.writeFile(chartFile, raw, 'utf8');
    console.log(
      `已保存：${path.relative(REPO_ROOT, chartFile)} (${post.chart.length} entries, ${raw.length} bytes)`,
    );
  }

  const audioUrl = post.song?.audio;
  if (typeof audioUrl !== 'string' || !audioUrl.startsWith('http')) {
    throw new Error(`社区谱 ${COMMUNITY_POST_ID} 缺少有效音频链接`);
  }
  await downloadFile(audioUrl, bgmFile, MIN_AUDIO_BYTES, `社区谱 ${COMMUNITY_POST_ID} 音频`);
}

async function ensureOfficialBgm001Expert() {
  const chartFile = path.join(CHARTS_DIR, 'bgm001-expert.json');
  if (await fileReady(chartFile, 1024)) {
    const stat = await fs.stat(chartFile);
    console.log(`已存在，跳过：${path.relative(REPO_ROOT, chartFile)} (${stat.size} bytes)`);
    return;
  }
  console.log(`拉取官谱 bgm001 Expert：${OFFICIAL_CHART_URL}`);
  const notes = await fetchJson(OFFICIAL_CHART_URL);
  if (!Array.isArray(notes) || notes.length === 0) {
    throw new Error('bgm001 Expert 谱面响应不是非空数组');
  }
  await fs.mkdir(CHARTS_DIR, { recursive: true });
  const raw = JSON.stringify(notes);
  await fs.writeFile(chartFile, raw, 'utf8');
  console.log(
    `已保存：${path.relative(REPO_ROOT, chartFile)} (${notes.length} entries, ${raw.length} bytes)`,
  );
}

async function main() {
  await ensureCommunity150030();
  await ensureOfficialBgm001Expert();
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
});
