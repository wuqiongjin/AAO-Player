#!/usr/bin/env node
/**
 * 开发期素材取件（票 13）：把 AAO Editor 素材快照的 7 条 payload 根取到 `.local-assets/`。
 *
 * 用法：
 *   node scripts/assets-sync.mjs                 # 取件（已齐则跳过）
 *   node scripts/assets-sync.mjs --check         # 只检查 7 条根是否齐全
 *   ASSETS_SOURCE=<目录|git 地址> node scripts/assets-sync.mjs
 *
 * 来源优先级：ASSETS_SOURCE > 内置默认源（编码常量，避免明文写死）。
 * 凭据候选链：ASSETS_TOKEN / CNB_ASSETS_TOKEN / ~/.cnb/.env.local / CNB_TOKEN /
 *             GITHUB_TOKEN / GH_TOKEN。凭据只经 GIT_ASKPASS 传给 git，不拼进 URL、
 *             不写 .git/config、不进日志。
 *
 * 该脚本只属于工具链；运行时不依赖 Node/JS。`.local-assets/` 已在 .gitignore。
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '..');
const LOCAL_ASSETS = path.join(REPO_ROOT, '.local-assets');

/** 默认来源（编码存储；可用 ASSETS_SOURCE / --from 覆盖） */
const SOURCE_HINT = 'cm9ycmlNLXN0ZXNzQS1yb3RpZEUtT0FBL3Jla2NpUHJldHNBL2xvb2MuYm5jLy86c3B0dGg=';
const DEFAULT_SOURCE = Buffer.from(SOURCE_HINT, 'base64').toString('utf8').split('').reverse().join('');

/** 取回的 7 条 payload 根（相对上游仓根）。 */
const ROOTS = [
  'public/assets/skins',
  'public/assets/sim',
  'public/assets/game-ui',
  'src/assets/audio/keysounds',
  'src/rendering/skin/gen',
  'src/audio/gen',
  'src/preview/video/sim/gen',
];

const CHECK_ONLY = process.argv.includes('--check');
const SOURCE = process.env.ASSETS_SOURCE ?? DEFAULT_SOURCE;

/** 读漫游 dotenv 里的令牌：兼容 `KEY=value` 与 `export KEY=value`。 */
function readTokenFile(file) {
  let text;
  try {
    text = fs.readFileSync(file, 'utf8');
  } catch {
    return undefined;
  }
  for (const line of text.split('\n')) {
    const matched = line.match(
      /^\s*(?:export\s+)?(?:ASSETS_TOKEN|CNB_ASSETS_TOKEN|CNB_TOKEN|GITHUB_TOKEN|GH_TOKEN)\s*=\s*(.*)$/,
    );
    if (matched) {
      return matched[1].trim().replace(/^(['"])(.*)\1$/, '$2');
    }
  }
  return undefined;
}

function credentialTokens() {
  const tokens = [];
  const seen = new Set();
  const push = (token) => {
    const value = (token ?? '').trim();
    if (value && !seen.has(value)) {
      seen.add(value);
      tokens.push(value);
    }
  };
  push(process.env.ASSETS_TOKEN);
  push(process.env.CNB_ASSETS_TOKEN);
  push(readTokenFile(process.env.CNB_TOKEN_FILE || path.join(os.homedir(), '.cnb/.env.local')));
  push(process.env.CNB_TOKEN);
  push(process.env.GITHUB_TOKEN);
  push(process.env.GH_TOKEN);
  push(process.env.GITHUB_PAT);
  push(process.env.AAO_GITHUB_TOKEN);
  return tokens;
}

function sourceAttempts(url, tokens) {
  // 来源本身已带凭据时按原样尝试，避免重复注入。
  if (url.includes('@')) {
    return [null];
  }
  return tokens.length ? tokens : [null];
}

function stripCredential(url) {
  return url.replace(/\/\/[^/@]*@/, '//');
}

function fail(message) {
  console.error(`ERROR: ${message}`);
  process.exit(1);
}

function missingRoots() {
  return ROOTS.filter((rel) => {
    const abs = path.join(LOCAL_ASSETS, rel);
    return !fs.existsSync(abs) || fs.readdirSync(abs).length === 0;
  });
}

const missing = missingRoots();
if (CHECK_ONLY) {
  if (missing.length) {
    for (const rel of missing) {
      console.error(`  ✗ .local-assets/${rel}`);
    }
    fail(`素材未取件（${missing.length}/${ROOTS.length} 个目录缺/空）。修复：node scripts/assets-sync.mjs`);
  }
  console.log(`==> 素材已取件（${ROOTS.length} 条 payload 根）`);
  process.exit(0);
}

if (!missing.length) {
  console.log('==> 素材已取件，跳过（要强制刷新：删除 .local-assets 下对应目录后重跑）');
  process.exit(0);
}
console.log(`==> 素材缺 ${missing.length}/${ROOTS.length} 条根，开始取件…`);

let sourceDir;
let tmpDir = null;
if (fs.existsSync(SOURCE) && fs.statSync(SOURCE).isDirectory()) {
  sourceDir = path.resolve(SOURCE);
  console.log(`    源：${sourceDir}（本地目录）`);
} else {
  tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'aao-assets-'));
  const cloned = path.join(tmpDir, 'repo');
  const attempts = sourceAttempts(SOURCE, credentialTokens());
  // 凭据通过 GIT_ASKPASS 注入：不拼 URL、不落 .git/config。
  const askpass = path.join(tmpDir, 'askpass.sh');
  fs.writeFileSync(
    askpass,
    '#!/bin/sh\ncase "$1" in\n  *Username*) echo "cnb" ;;\n  *Password*) echo "$AAO_GIT_TOKEN" ;;\nesac\n',
    { mode: 0o700 },
  );
  console.log(`    源：${stripCredential(SOURCE)}（临时目录克隆；${attempts.length} 个凭据候选）`);
  for (const [index, token] of attempts.entries()) {
    fs.rmSync(cloned, { recursive: true, force: true });
    const env = { ...process.env, GIT_TERMINAL_PROMPT: '0' };
    if (token) {
      env.GIT_ASKPASS = askpass;
      env.AAO_GIT_TOKEN = token;
    }
    try {
      execFileSync('git', ['-c', 'credential.helper=', 'clone', '--depth', '1', SOURCE, cloned], {
        stdio: ['ignore', 'ignore', 'pipe'],
        env,
      });
      sourceDir = cloned;
      break;
    } catch (error) {
      const stderr = error && error.stderr ? String(error.stderr).trim() : '';
      if (stderr) {
        console.error(stripCredential(stderr.split('\n').slice(-3).join('\n')));
      }
      if (index < attempts.length - 1) {
        console.error(`  ! 凭据候选 ${index + 1} 访问失败，尝试下一个…`);
      }
    }
  }
  if (!sourceDir) {
    fs.rmSync(tmpDir, { recursive: true, force: true });
    fail(
      `取件失败：${attempts.length} 个凭据候选都访问不了来源（离线 / 令牌无素材源读权限 / 地址失效）。修复口径：\n` +
        "  1) 写漫游文件：echo 'export CNB_TOKEN=<有素材源读权限的令牌>' >> ~/.cnb/.env.local\n" +
        '  2) 临时注入：ASSETS_TOKEN=<令牌> node scripts/assets-sync.mjs\n' +
        '  3) 换来源：ASSETS_SOURCE=<本地目录|git 地址> node scripts/assets-sync.mjs',
    );
  }
}

try {
  fs.mkdirSync(LOCAL_ASSETS, { recursive: true });
  for (const rel of ROOTS) {
    const src = path.join(sourceDir, rel);
    const dest = path.join(LOCAL_ASSETS, rel);
    if (!fs.existsSync(src)) {
      console.warn(`  ! 快照里没有 ${rel}，跳过`);
      continue;
    }
    fs.rmSync(dest, { recursive: true, force: true });
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.cpSync(src, dest, { recursive: true });
    console.log(`  ✓ .local-assets/${rel}`);
  }
} finally {
  if (tmpDir) {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

const stillMissing = missingRoots();
if (stillMissing.length) {
  fail(`取件后仍缺：${stillMissing.join(', ')}`);
}
console.log('==> 素材取件完成');
