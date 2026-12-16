#!/usr/bin/env node
/**
 * 把 `.local-assets/` 里的上游快照物化为 AAO Player 标准资源包（票 13）。
 *
 * 输入：`scripts/assets-sync.mjs` 取回的 7 条 payload 根 + `*.gen.ts` 注册表。
 * 输出：`.local-assets/packs/bundled/aao-packs/<category>/<id>/...`（构建期嵌入根）。
 * 旁车：`.local-assets/packs/bundled/_materialization.json`（记录上游 gen 的 SHA-256，
 *       不污染 pack.json）。
 *
 * 用法：
 *   node scripts/dev/materialize-packs.mjs
 *
 * 运行时不依赖本脚本；包一旦物化即可被 loader 直接读取。
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import module from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import zlib from 'node:zlib';

let validatePackManifest;

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '../..');
const LOCAL_ASSETS = path.join(REPO_ROOT, '.local-assets');
const PUBLIC_ASSETS = path.join(LOCAL_ASSETS, 'public/assets');
const KEYSOUND_ROOT = path.join(LOCAL_ASSETS, 'src/assets/audio/keysounds');
const OUT_ROOT = path.join(LOCAL_ASSETS, 'packs/bundled');
const PACKS_ROOT = path.join(OUT_ROOT, 'aao-packs');
const SIDECAR = path.join(OUT_ROOT, '_materialization.json');
const BUNDLE_VERSION_FILE = '_bundle-version.txt';

const GEN_FILES = {
  noteSkin: 'src/rendering/skin/gen/noteSkinRegistry.gen.ts',
  simPacks: 'src/preview/video/sim/gen/simAssetPacks.gen.ts',
  keySound: 'src/audio/gen/keySoundRegistry.gen.ts',
};

const JUDGE_REGIONS = {
  perfect: { x: 9, y: 185, w: 270, h: 63 },
  great: { x: 2, y: 106, w: 221, h: 68 },
  good: { x: 229, y: 106, w: 216, h: 68 },
  bad: { x: 169, y: 34, w: 146, h: 69 },
  miss: { x: 1, y: 34, w: 163, h: 69 },
  slow: { x: 318, y: 41, w: 143, h: 30 },
  fast: { x: 318, y: 73, w: 143, h: 30 },
  auto: { x: 297, y: 185, w: 188, h: 63 },
};

const INLINE_SUFFIX = '?aao-inline';

function fail(message) {
  console.error(`ERROR: ${message}`);
  process.exit(1);
}

function ensureSnapshot() {
  const required = [
    'public/assets/skins',
    'public/assets/sim',
    'public/assets/game-ui',
    'src/assets/audio/keysounds',
    GEN_FILES.noteSkin,
    GEN_FILES.simPacks,
    GEN_FILES.keySound,
  ];
  const missing = required.filter((rel) => !fs.existsSync(path.join(LOCAL_ASSETS, rel)));
  if (missing.length) {
    fail(`缺少上游快照：${missing.join(', ')}。先运行 node scripts/assets-sync.mjs`);
  }
}

function registerTsHooks() {
  if (typeof module.registerHooks !== 'function' || typeof module.stripTypeScriptTypes !== 'function') {
    fail('需要 Node >= 22.15（module.registerHooks + stripTypeScriptTypes）才能直接 import *.gen.ts');
  }
  module.registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier.includes('?inline')) {
        const [bare] = specifier.split('?inline');
        const resolved = nextResolve(bare, context);
        return { url: `${resolved.url}${INLINE_SUFFIX}`, shortCircuit: true };
      }
      const isRelative = specifier.startsWith('./') || specifier.startsWith('../');
      const hasKnownExtension = /\.(?:[cm]?js|json|ts)$/.test(specifier);
      if (isRelative && !hasKnownExtension) {
        for (const candidate of [`${specifier}.ts`, `${specifier}/index.ts`]) {
          try {
            return nextResolve(candidate, context);
          } catch {
            // 尝试下一个候选
          }
        }
      }
      return nextResolve(specifier, context);
    },
    load(url, context, nextLoad) {
      if (url.endsWith(INLINE_SUFFIX)) {
        const filePath = fileURLToPath(url.slice(0, -INLINE_SUFFIX.length));
        if (!fs.existsSync(filePath)) {
          throw new Error(`?inline 资源不存在：${filePath}`);
        }
        return {
          format: 'module',
          source: `export default ${JSON.stringify(filePath)};`,
          shortCircuit: true,
        };
      }
      if (url.endsWith('.ts')) {
        const source = fs.readFileSync(fileURLToPath(url), 'utf8');
        return {
          format: 'module',
          source: module.stripTypeScriptTypes(source),
          shortCircuit: true,
        };
      }
      return nextLoad(url, context);
    },
  });
}

function sha256(buffer) {
  return crypto.createHash('sha256').update(buffer).digest('hex');
}

function sha256File(file) {
  return sha256(fs.readFileSync(file));
}

function readPngSize(file) {
  const buffer = fs.readFileSync(file);
  if (buffer.length < 24 || buffer.toString('ascii', 1, 4) !== 'PNG') {
    throw new Error(`不是 PNG：${file}`);
  }
  return { width: buffer.readUInt32BE(16), height: buffer.readUInt32BE(20) };
}

function resolvePublicAsset(assetPath) {
  const rel = assetPath.replace(/^\.\//, '');
  if (!rel.startsWith('assets/')) {
    throw new Error(`上游资源路径不在 public/assets 下：${assetPath}`);
  }
  const abs = path.join(LOCAL_ASSETS, 'public', rel);
  if (!fs.existsSync(abs)) {
    throw new Error(`上游资源缺失：${abs}`);
  }
  return abs;
}

function copyIntoPack(packRoot, sourceAbs, relativePath) {
  const dest = path.join(packRoot, relativePath);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.copyFileSync(sourceAbs, dest);
  return dest;
}

function copyTreeIntoPack(packRoot, sourceDir, relativeDir) {
  if (!fs.existsSync(sourceDir)) {
    throw new Error(`上游目录缺失：${sourceDir}`);
  }
  const files = [];
  const walk = (dir, rel) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === '.DS_Store') {
        continue;
      }
      const abs = path.join(dir, entry.name);
      const nextRel = rel ? `${rel}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        walk(abs, nextRel);
      } else if (entry.isFile()) {
        copyIntoPack(packRoot, abs, nextRel);
        files.push(nextRel);
      }
    }
  };
  walk(sourceDir, relativeDir);
  return files.sort();
}

function writePackJson(packRoot, manifest) {
  fs.writeFileSync(path.join(packRoot, 'pack.json'), `${JSON.stringify(manifest, null, 2)}\n`);
}

function atlasOf(sourceAbs, relativePath) {
  const size = readPngSize(sourceAbs);
  return { file: relativePath, width: size.width, height: size.height };
}

function displayLabel(skinName, fallback) {
  return skinName?.find((name) => typeof name === 'string' && name.length > 0) ?? fallback;
}

function noteSkinPacks(noteSkinModule) {
  const created = [];
  for (const pack of noteSkinModule.NOTE_SKIN_PACKS) {
    const category = pack.kind === 'note' ? 'note-skin' : 'directional-flick';
    const packRoot = path.join(PACKS_ROOT, category, pack.id);
    fs.mkdirSync(packRoot, { recursive: true });

    const atlasSource = resolvePublicAsset(pack.atlas);
    const atlasName = path.basename(atlasSource);
    copyIntoPack(packRoot, atlasSource, atlasName);

    if (pack.kind === 'note') {
      const bandSource = resolvePublicAsset(pack.band);
      const bandName = path.basename(bandSource);
      copyIntoPack(packRoot, bandSource, bandName);

      let bandSp = null;
      if (pack.bandSp) {
        const source = resolvePublicAsset(pack.bandSp);
        const name = path.basename(source);
        copyIntoPack(packRoot, source, name);
        bandSp = atlasOf(source, name);
      }
      let simultaneous = null;
      if (pack.simultaneous) {
        const source = resolvePublicAsset(pack.simultaneous);
        const name = path.basename(source);
        copyIntoPack(packRoot, source, name);
        simultaneous = atlasOf(source, name);
      }

      const manifest = {
        schemaVersion: 1,
        category,
        id: pack.id,
        label: pack.label,
        ...(pack.skinName ? { skinName: pack.skinName } : {}),
        atlas: atlasOf(atlasSource, atlasName),
        sprites: {
          tap: pack.tap,
          tapVirtual: pack.tapVirtual,
          flick: pack.flick,
          skill: pack.skill,
          long: pack.long,
          flickTop: pack.flickTop,
          slideAmong: pack.slideAmong,
        },
        ink: pack.ink,
        band: atlasOf(bandSource, bandName),
        bandSp,
        simultaneous,
        pairedDir: pack.pairedDir,
      };
      writePackJson(packRoot, manifest);
      created.push({ category, id: pack.id, root: packRoot });
      continue;
    }

    const manifest = {
      schemaVersion: 1,
      category,
      id: pack.id,
      label: pack.label,
      ...(pack.skinName ? { skinName: pack.skinName } : {}),
      atlas: atlasOf(atlasSource, atlasName),
      sprites: {
        dirL: pack.dirL,
        dirR: pack.dirR,
        flickTopL: pack.flickTopL,
        flickTopR: pack.flickTopR,
      },
      ink: pack.ink,
      ...(pack.inkL ? { inkL: pack.inkL } : {}),
      ...(pack.inkR ? { inkR: pack.inkR } : {}),
    };
    writePackJson(packRoot, manifest);
    created.push({ category, id: pack.id, root: packRoot });
  }
  return created;
}

function simPacks(simPackModule) {
  const created = [];
  for (const pack of simPackModule.SIM_ASSET_PACKS.field) {
    const sourceDir = path.join(PUBLIC_ASSETS, 'sim/fieldskin/jp', `${pack.id}_rip`);
    const packRoot = path.join(PACKS_ROOT, 'fieldskin', pack.id);
    fs.mkdirSync(packRoot, { recursive: true });
    for (const file of [pack.field, pack.playLine]) {
      const source = path.join(sourceDir, file);
      if (!fs.existsSync(source)) {
        throw new Error(`场地包 ${pack.id} 缺少文件：${source}`);
      }
      copyIntoPack(packRoot, source, file);
    }
    const manifest = {
      schemaVersion: 1,
      category: 'fieldskin',
      id: pack.id,
      label: displayLabel(pack.skinName, pack.id),
      ...(pack.skinName ? { skinName: pack.skinName } : {}),
      field: pack.field,
      playLine: pack.playLine,
    };
    writePackJson(packRoot, manifest);
    created.push({ category: 'fieldskin', id: pack.id, root: packRoot });
  }

  for (const pack of simPackModule.SIM_ASSET_PACKS.background) {
    const sourceDir = path.join(PUBLIC_ASSETS, 'sim/bgskin/jp', `${pack.id}_rip`);
    const source = path.join(sourceDir, pack.background);
    if (!fs.existsSync(source)) {
      throw new Error(`背景包 ${pack.id} 缺少文件：${source}`);
    }
    const packRoot = path.join(PACKS_ROOT, 'bgskin', pack.id);
    fs.mkdirSync(packRoot, { recursive: true });
    copyIntoPack(packRoot, source, pack.background);
    const manifest = {
      schemaVersion: 1,
      category: 'bgskin',
      id: pack.id,
      label: displayLabel(pack.skinName, pack.id),
      ...(pack.skinName ? { skinName: pack.skinName } : {}),
      background: pack.background,
    };
    writePackJson(packRoot, manifest);
    created.push({ category: 'bgskin', id: pack.id, root: packRoot });
  }
  return created;
}

function gameUiPack() {
  const packRoot = path.join(PACKS_ROOT, 'game-ui', 'default');
  fs.mkdirSync(packRoot, { recursive: true });

  const files = copyTreeIntoPack(packRoot, path.join(PUBLIC_ASSETS, 'game-ui'), 'game-ui');
  for (const sprite of ['combo.png', 'digits.png', 'particles.png']) {
    const source = path.join(PUBLIC_ASSETS, 'sim/sprites/jp', sprite);
    const relativePath = `sim/sprites/jp/${sprite}`;
    copyIntoPack(packRoot, source, relativePath);
    files.push(relativePath);
  }
  files.sort();

  const judgeAtlas = 'game-ui/judgeskin/skin00/judge.png';
  let judge;
  if (files.includes(judgeAtlas)) {
    const size = readPngSize(path.join(packRoot, judgeAtlas));
    judge = {
      atlas: judgeAtlas,
      width: size.width,
      height: size.height,
      regions: JUDGE_REGIONS,
    };
  }

  const rankSs = 'game-ui/result/rank-letter-ss.png';
  const rankLetters = files.includes(rankSs)
    ? { supported: ['ss'], files: { ss: rankSs } }
    : undefined;

  const manifest = {
    schemaVersion: 1,
    category: 'game-ui',
    id: 'default',
    label: 'Default Game UI',
    files,
    ...(judge ? { judge } : {}),
    ...(rankLetters ? { rankLetters } : {}),
  };
  writePackJson(packRoot, manifest);
  return { category: 'game-ui', id: 'default', root: packRoot, fileCount: files.length };
}

function keysoundPackRelativePath(sourceAbs, packId) {
  const rel = path.relative(KEYSOUND_ROOT, sourceAbs).split(path.sep).join('/');
  if (rel.startsWith(`${packId}/`)) {
    return rel.slice(packId.length + 1);
  }
  if (rel.startsWith('shared/')) {
    return rel;
  }
  throw new Error(`键音采样不在 ${packId}/ 或 shared/ 下：${rel}`);
}

async function keysoundPacks(keySoundModule) {
  const created = [];
  for (const entry of keySoundModule.GENERATED_KEY_SOUND_PACKS) {
    const set = await entry.load();
    const packRoot = path.join(PACKS_ROOT, 'keysound', entry.id);
    fs.mkdirSync(packRoot, { recursive: true });

    const used = new Map();
    const copySampleAndGetPath = (sourceAbs) => {
      if (!sourceAbs || typeof sourceAbs !== 'string') {
        throw new Error(`键音包 ${entry.id} 的采样缺少源文件`);
      }
      const rel = keysoundPackRelativePath(sourceAbs, entry.id);
      if (!used.has(rel)) {
        copyIntoPack(packRoot, sourceAbs, rel);
        used.set(rel, true);
      }
      return rel;
    };

    const samples = {
      tap: copySampleAndGetPath(set.samples.tap?.src),
      slide: copySampleAndGetPath(set.samples.slide?.src),
      flick: copySampleAndGetPath(set.samples.flick?.src),
      skill: copySampleAndGetPath(set.samples.skill?.src),
      directional: {
        1: copySampleAndGetPath(set.samples.directional?.tierSrcs?.[1]),
        2: copySampleAndGetPath(set.samples.directional?.tierSrcs?.[2]),
        3: copySampleAndGetPath(set.samples.directional?.tierSrcs?.[3]),
      },
    };
    if (set.samples.miss?.src) {
      samples.miss = copySampleAndGetPath(set.samples.miss.src);
    }
    // 上游注册表暂未声明 great / good / stage / slideHoldLoop；官方 tapseskin 里有对应文件时直接补齐。
    for (const [key, fileName] of [
      ['great', 'great.mp3'],
      ['good', 'good.mp3'],
      ['stage', 'game_button.mp3'],
    ]) {
      const sourceAbs = path.join(KEYSOUND_ROOT, entry.id, fileName);
      if (fs.existsSync(sourceAbs)) {
        samples[key] = copySampleAndGetPath(sourceAbs);
      }
    }

    const holdSource = path.join(KEYSOUND_ROOT, entry.id, 'SE_RHYTHM_TAP_LONG.mp3');
    if (fs.existsSync(holdSource)) {
      // 官方 skin02/03 的 TAP_LONG 是数字静音（整段 0 样本）；这些皮肤回退到 skin00，
      // 避免按住长条时无声。静音 MP3 的 deflate 压缩率远低于正常音频。
      const raw = fs.readFileSync(holdSource);
      const compressed = zlib.deflateSync(raw, { level: 6 }).length;
      const silent = raw.length === 0 || compressed / raw.length < 0.5;
      const fallbackSource = path.join(KEYSOUND_ROOT, 'skin00', 'SE_RHYTHM_TAP_LONG.mp3');
      if (silent && entry.id !== 'skin00' && fs.existsSync(fallbackSource)) {
        copyIntoPack(packRoot, fallbackSource, 'shared/hold_loop.mp3');
        samples.slideHoldLoop = 'shared/hold_loop.mp3';
      } else {
        samples.slideHoldLoop = copySampleAndGetPath(holdSource);
      }
    }

    const manifest = {
      schemaVersion: 1,
      category: 'keysound',
      id: entry.id,
      label: entry.label,
      samples,
    };
    writePackJson(packRoot, manifest);
    created.push({ category: 'keysound', id: entry.id, root: packRoot });
  }
  return created;
}

function manifestFiles(manifest) {
  switch (manifest.category) {
    case 'note-skin':
      return [
        manifest.atlas.file,
        manifest.band.file,
        ...(manifest.bandSp ? [manifest.bandSp.file] : []),
        ...(manifest.simultaneous ? [manifest.simultaneous.file] : []),
      ];
    case 'directional-flick':
      return [manifest.atlas.file];
    case 'fieldskin':
      return [manifest.field, manifest.playLine];
    case 'bgskin':
      return [manifest.background];
    case 'game-ui':
      return manifest.files;
    case 'keysound':
      return [
        manifest.samples.tap,
        manifest.samples.slide,
        manifest.samples.flick,
        manifest.samples.skill,
        manifest.samples.directional[1],
        manifest.samples.directional[2],
        manifest.samples.directional[3],
        ...(manifest.samples.miss ? [manifest.samples.miss] : []),
        ...(manifest.samples.great ? [manifest.samples.great] : []),
        ...(manifest.samples.good ? [manifest.samples.good] : []),
        ...(manifest.samples.stage ? [manifest.samples.stage] : []),
        ...(manifest.samples.slideHoldLoop ? [manifest.samples.slideHoldLoop] : []),
      ];
  }
}

function validateMaterialized(created) {
  for (const pack of created) {
    const raw = JSON.parse(fs.readFileSync(path.join(pack.root, 'pack.json'), 'utf8'));
    const result = validatePackManifest(raw);
    if (!result.ok) {
      const detail = result.issues.map((issue) => `${issue.path || '<root>'}: ${issue.message}`).join('; ');
      throw new Error(`物化产物校验失败 ${pack.category}/${pack.id}：${detail}`);
    }
    for (const file of manifestFiles(result.manifest)) {
      if (!fs.existsSync(path.join(pack.root, file))) {
        throw new Error(`物化产物缺文件 ${pack.category}/${pack.id}：${file}`);
      }
    }
  }
}

function listFiles(dir) {
  const files = [];
  const walk = (current, rel) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const abs = path.join(current, entry.name);
      const nextRel = rel ? `${rel}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        walk(abs, nextRel);
      } else if (entry.isFile()) {
        files.push(nextRel);
      }
    }
  };
  walk(dir, '');
  return files.sort();
}

function computeBundleVersion(packsRoot) {
  const hash = crypto.createHash('sha256');
  for (const rel of listFiles(packsRoot)) {
    if (rel === BUNDLE_VERSION_FILE) {
      continue;
    }
    hash.update(rel);
    hash.update('\0');
    hash.update(sha256File(path.join(packsRoot, rel)));
    hash.update('\n');
  }
  return hash.digest('hex');
}

function writeSidecar(bundleVersion, created) {
  const packs = {};
  for (const pack of created.sort((a, b) =>
    `${a.category}/${a.id}`.localeCompare(`${b.category}/${b.id}`),
  )) {
    const files = listFiles(pack.root);
    let bytes = 0;
    for (const file of files) {
      bytes += fs.statSync(path.join(pack.root, file)).size;
    }
    packs[`${pack.category}/${pack.id}`] = { files: files.length, bytes };
  }
  const sidecar = {
    schemaVersion: 1,
    generatedBy: 'scripts/dev/materialize-packs.mjs',
    generatedAt: new Date().toISOString(),
    sources: Object.fromEntries(
      Object.values(GEN_FILES).map((rel) => [rel, sha256File(path.join(LOCAL_ASSETS, rel))]),
    ),
    bundleVersion,
    packs,
  };
  fs.writeFileSync(SIDECAR, `${JSON.stringify(sidecar, null, 2)}\n`);
}

async function main() {
  ensureSnapshot();
  registerTsHooks();
  ({ validatePackManifest } = await import(
    pathToFileURL(path.join(REPO_ROOT, 'src/assets/packs/validate.ts')).href
  ));

  const noteSkinModule = await import(pathToFileURL(path.join(LOCAL_ASSETS, GEN_FILES.noteSkin)).href);
  const simPackModule = await import(pathToFileURL(path.join(LOCAL_ASSETS, GEN_FILES.simPacks)).href);
  const keySoundModule = await import(pathToFileURL(path.join(LOCAL_ASSETS, GEN_FILES.keySound)).href);

  fs.rmSync(PACKS_ROOT, { recursive: true, force: true });
  fs.mkdirSync(PACKS_ROOT, { recursive: true });

  const created = [
    ...noteSkinPacks(noteSkinModule),
    ...simPacks(simPackModule),
    ...(await keysoundPacks(keySoundModule)),
  ];
  const gameUi = gameUiPack();
  created.push(gameUi);

  if (created.length !== 54) {
    throw new Error(
      `预期物化 54 个包，实际 ${created.length}。上游快照可能已变更，请复核票 13 的包清单与计数。`,
    );
  }
  if (gameUi.fileCount !== 27) {
    throw new Error(
      `game-ui 完整包预期 27 个文件，实际 ${gameUi.fileCount}。上游快照可能已变更，请复核票 13。`,
    );
  }

  validateMaterialized(created);

  const bundleVersion = computeBundleVersion(PACKS_ROOT);
  fs.writeFileSync(path.join(PACKS_ROOT, BUNDLE_VERSION_FILE), `${bundleVersion}\n`);
  writeSidecar(bundleVersion, created);

  const counts = {};
  for (const pack of created) {
    counts[pack.category] = (counts[pack.category] ?? 0) + 1;
  }
  console.log(`==> 物化完成：${created.length} 个包（bundleVersion=${bundleVersion.slice(0, 12)}…）`);
  for (const category of Object.keys(counts).sort()) {
    console.log(`    ${category}: ${counts[category]}`);
  }
  console.log(`    game-ui files: ${gameUi.fileCount}`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
