import {
  JUDGE_KINDS,
  PACK_SCHEMA_VERSION,
  isPackCategory,
  type BackgroundSkinPackManifest,
  type DirectionalFlickPackManifest,
  type DirectionalFlickSprites,
  type FieldSkinPackManifest,
  type GameUiJudge,
  type GameUiPackManifest,
  type GameUiRankLetters,
  type JudgeKind,
  type KeySoundPackManifest,
  type KeySoundSamples,
  type NoteSkinPackManifest,
  type NoteSkinSprites,
  type PackAtlas,
  type PackCategory,
  type PackInk,
  type PackInkBox,
  type PackManifest,
  type PackRect,
} from './types';

export interface PackValidationIssue {
  /** 出错字段的 JSON 路径，例如 `sprites.tap[2].w`。 */
  path: string;
  message: string;
}

export type PackValidationResult =
  | { ok: true; manifest: PackManifest }
  | { ok: false; issues: PackValidationIssue[] };

const SAFE_ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const RANK_LETTER_RE = /^[a-z][a-z0-9-]*$/;
const MAX_SPRITE_LANES = 7;

const COMMON_KEYS = ['schemaVersion', 'category', 'id', 'label', 'skinName'] as const;

const CATEGORY_KEYS: Record<PackCategory, readonly string[]> = {
  'note-skin': ['atlas', 'sprites', 'ink', 'band', 'bandSp', 'simultaneous', 'pairedDir'],
  'directional-flick': ['atlas', 'sprites', 'ink', 'inkL', 'inkR'],
  fieldskin: ['field', 'playLine'],
  bgskin: ['background'],
  'game-ui': ['files', 'judge', 'rankLetters'],
  keysound: ['samples'],
};

const NOTE_SKIN_SPRITE_KEYS = [
  'tap',
  'tapVirtual',
  'flick',
  'skill',
  'long',
  'flickTop',
  'slideAmong',
] as const;

const DIRECTIONAL_SPRITE_KEYS = ['dirL', 'dirR', 'flickTopL', 'flickTopR'] as const;

interface SpriteBounds {
  width: number;
  height: number;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

function push(issues: PackValidationIssue[], path: string, message: string): void {
  issues.push({ path, message });
}

/** 校验包内相对路径：禁止绝对路径、反斜杠、`..` / `.` 段、盘符与 URI scheme。 */
export function isSafePackRelativePath(value: unknown): value is string {
  if (typeof value !== 'string' || value.length === 0 || value.length > 512) {
    return false;
  }
  if (value !== value.trim()) {
    return false;
  }
  if (value.includes('\\') || value.includes('\0') || value.includes(':')) {
    return false;
  }
  if (value.startsWith('/') || value.startsWith('~')) {
    return false;
  }
  const parts = value.split('/');
  return parts.every((part) => part !== '' && part !== '.' && part !== '..');
}

export function isSafePackId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 128 && SAFE_ID_RE.test(value);
}

function validateRelativePath(
  value: unknown,
  path: string,
  issues: PackValidationIssue[],
): string | null {
  if (!isSafePackRelativePath(value)) {
    push(issues, path, '必须是包内相对路径（禁止绝对路径、反斜杠、.. 越界与 URI scheme）');
    return null;
  }
  return value;
}

function validateAtlas(value: unknown, path: string, issues: PackValidationIssue[]): PackAtlas | null {
  if (!isRecord(value)) {
    push(issues, path, '必须是图集对象');
    return null;
  }
  const file = validateRelativePath(value.file, `${path}.file`, issues);
  const width = value.width;
  const height = value.height;
  if (!isFiniteNumber(width) || width <= 0) {
    push(issues, `${path}.width`, '必须是正数');
  }
  if (!isFiniteNumber(height) || height <= 0) {
    push(issues, `${path}.height`, '必须是正数');
  }
  if (file === null || !isFiniteNumber(width) || !isFiniteNumber(height) || width <= 0 || height <= 0) {
    return null;
  }
  return { file, width, height };
}

function validateRect(
  value: unknown,
  path: string,
  issues: PackValidationIssue[],
  bounds?: SpriteBounds,
): PackRect | null {
  if (!isRecord(value)) {
    push(issues, path, '必须是矩形对象');
    return null;
  }
  const { x, y, w, h } = value;
  for (const [key, raw] of Object.entries({ x, y, w, h })) {
    if (!isFiniteNumber(raw)) {
      push(issues, `${path}.${key}`, '必须是有限数字');
    }
  }
  if (!isFiniteNumber(x) || !isFiniteNumber(y) || !isFiniteNumber(w) || !isFiniteNumber(h)) {
    return null;
  }
  if (w <= 0 || h <= 0) {
    push(issues, path, '矩形宽高必须为正数');
    return null;
  }
  if (x < 0 || y < 0) {
    push(issues, path, '矩形坐标不能为负');
    return null;
  }
  if (bounds && (x + w > bounds.width || y + h > bounds.height)) {
    push(issues, path, `矩形超出图集边界 ${bounds.width}×${bounds.height}`);
    return null;
  }
  return { x, y, w, h };
}

function validateRectArray(
  value: unknown,
  path: string,
  issues: PackValidationIssue[],
  bounds?: SpriteBounds,
): (PackRect | null)[] | null {
  if (!Array.isArray(value)) {
    push(issues, path, `必须是数组（最长 ${MAX_SPRITE_LANES} 项）`);
    return null;
  }
  if (value.length > MAX_SPRITE_LANES) {
    push(issues, path, `最多 ${MAX_SPRITE_LANES} 项`);
  }
  const before = issues.length;
  const rects = value.slice(0, MAX_SPRITE_LANES).map((entry, index) => {
    if (entry === null) {
      return null;
    }
    return validateRect(entry, `${path}[${index}]`, issues, bounds);
  });
  return issues.length > before ? null : rects;
}

function validateInkBoxes(
  value: unknown,
  path: string,
  issues: PackValidationIssue[],
): Record<string, PackInkBox> | null {
  if (!isRecord(value)) {
    push(issues, path, '必须是墨迹缩进对象');
    return null;
  }
  const before = issues.length;
  const result: Record<string, PackInkBox> = {};
  for (const [name, raw] of Object.entries(value)) {
    if (!isRecord(raw)) {
      push(issues, `${path}.${name}`, '必须是墨迹缩进对象');
      continue;
    }
    const box: PackInkBox = { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = true;
    for (const key of ['left', 'top', 'right', 'bottom'] as const) {
      const num = raw[key];
      if (!isFiniteNumber(num) || num < 0) {
        push(issues, `${path}.${name}.${key}`, '必须是非负有限数字');
        ok = false;
      } else {
        box[key] = num;
      }
    }
    if (ok) {
      result[name] = box;
    }
  }
  return issues.length > before ? null : result;
}

function validateInkPair(
  value: unknown,
  path: string,
  issues: PackValidationIssue[],
): PackInk | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (!isRecord(value)) {
    push(issues, path, '必须是墨迹对象');
    return undefined;
  }
  const inkLeft = value.inkLeft;
  const inkRight = value.inkRight;
  if (!isFiniteNumber(inkLeft) || !isFiniteNumber(inkRight)) {
    push(issues, path, 'inkLeft / inkRight 必须是有限数字');
    return undefined;
  }
  return { inkLeft, inkRight };
}

function validateSkinName(
  value: unknown,
  issues: PackValidationIssue[],
): (string | null)[] | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (!Array.isArray(value) || value.length !== 5) {
    push(issues, 'skinName', '必须是 5 项数组（jp / en / tw / cn / kr）');
    return undefined;
  }
  const result: (string | null)[] = [];
  for (let i = 0; i < value.length; i++) {
    const entry = value[i];
    if (entry !== null && typeof entry !== 'string') {
      push(issues, `skinName[${i}]`, '必须是字符串或 null');
      return undefined;
    }
    result.push(entry);
  }
  return result;
}

function validateSprites(
  value: unknown,
  category: 'note-skin' | 'directional-flick',
  bounds: SpriteBounds | null,
  issues: PackValidationIssue[],
): NoteSkinSprites | DirectionalFlickSprites | null {
  if (!isRecord(value)) {
    push(issues, 'sprites', '必须是精灵对象');
    return null;
  }
  const allowed: readonly string[] =
    category === 'note-skin' ? NOTE_SKIN_SPRITE_KEYS : DIRECTIONAL_SPRITE_KEYS;
  const foreign = category === 'note-skin' ? DIRECTIONAL_SPRITE_KEYS : NOTE_SKIN_SPRITE_KEYS;
  for (const key of foreign) {
    if (key in value) {
      push(issues, `sprites.${key}`, '与当前类别不匹配（类别与内容错放）');
    }
  }

  const before = issues.length;
  if (category === 'note-skin') {
    const result = {} as NoteSkinSprites;
    for (const key of ['tap', 'tapVirtual', 'flick', 'skill', 'long'] as const) {
      const rects = validateRectArray(value[key], `sprites.${key}`, issues, bounds ?? undefined);
      if (rects) {
        result[key] = rects;
      }
    }
    for (const key of ['flickTop', 'slideAmong'] as const) {
      const rect = value[key] === null ? null : validateRect(value[key], `sprites.${key}`, issues, bounds ?? undefined);
      if (value[key] !== undefined && rect !== null) {
        result[key] = rect;
      } else if (value[key] === null) {
        result[key] = null;
      } else if (value[key] === undefined) {
        push(issues, `sprites.${key}`, '缺少必需字段（可为 null）');
      }
    }
    return issues.length > before ? null : result;
  }

  const result = {} as DirectionalFlickSprites;
  for (const key of ['dirL', 'dirR'] as const) {
    const rects = validateRectArray(value[key], `sprites.${key}`, issues, bounds ?? undefined);
    if (rects) {
      result[key] = rects;
    }
  }
  for (const key of ['flickTopL', 'flickTopR'] as const) {
    const rect = value[key] === null ? null : validateRect(value[key], `sprites.${key}`, issues, bounds ?? undefined);
    if (value[key] !== undefined && rect !== null) {
      result[key] = rect;
    } else if (value[key] === null) {
      result[key] = null;
    } else if (value[key] === undefined) {
      push(issues, `sprites.${key}`, '缺少必需字段（可为 null）');
    }
  }
  return issues.length > before ? null : result;
}

function validateNoteSkin(
  raw: Record<string, unknown>,
  base: { schemaVersion: number; id: string; label: string; skinName?: (string | null)[] },
  issues: PackValidationIssue[],
): NoteSkinPackManifest | null {
  const before = issues.length;
  const atlas = validateAtlas(raw.atlas, 'atlas', issues);
  const sprites = validateSprites(raw.sprites, 'note-skin', atlas, issues);
  const ink = validateInkBoxes(raw.ink, 'ink', issues);
  const band = validateAtlas(raw.band, 'band', issues);

  let bandSp: PackAtlas | null | undefined;
  if (raw.bandSp === null) {
    bandSp = null;
  } else if (raw.bandSp !== undefined) {
    bandSp = validateAtlas(raw.bandSp, 'bandSp', issues);
  }

  let simultaneous: PackAtlas | null | undefined;
  if (raw.simultaneous === null) {
    simultaneous = null;
  } else if (raw.simultaneous !== undefined) {
    simultaneous = validateAtlas(raw.simultaneous, 'simultaneous', issues);
  }

  let pairedDir: string | null | undefined;
  if (raw.pairedDir === null) {
    pairedDir = null;
  } else if (raw.pairedDir !== undefined) {
    if (isSafePackId(raw.pairedDir)) {
      pairedDir = raw.pairedDir;
    } else {
      push(issues, 'pairedDir', '必须是合法的方向键包 id 或 null');
    }
  }

  if (issues.length > before || !atlas || !sprites || !ink || !band) {
    return null;
  }
  return {
    ...base,
    category: 'note-skin',
    atlas,
    sprites: sprites as NoteSkinSprites,
    ink,
    band,
    ...(bandSp !== undefined ? { bandSp } : {}),
    ...(simultaneous !== undefined ? { simultaneous } : {}),
    ...(pairedDir !== undefined ? { pairedDir } : {}),
  };
}

function validateDirectionalFlick(
  raw: Record<string, unknown>,
  base: { schemaVersion: number; id: string; label: string; skinName?: (string | null)[] },
  issues: PackValidationIssue[],
): DirectionalFlickPackManifest | null {
  const before = issues.length;
  const atlas = validateAtlas(raw.atlas, 'atlas', issues);
  const sprites = validateSprites(raw.sprites, 'directional-flick', atlas, issues);
  const ink = validateInkBoxes(raw.ink, 'ink', issues);
  const inkL = validateInkPair(raw.inkL, 'inkL', issues);
  const inkR = validateInkPair(raw.inkR, 'inkR', issues);

  if (issues.length > before || !atlas || !sprites || !ink) {
    return null;
  }
  return {
    ...base,
    category: 'directional-flick',
    atlas,
    sprites: sprites as DirectionalFlickSprites,
    ink,
    ...(inkL ? { inkL } : {}),
    ...(inkR ? { inkR } : {}),
  };
}

function validateJudge(
  value: unknown,
  files: Set<string>,
  issues: PackValidationIssue[],
): GameUiJudge | null {
  if (!isRecord(value)) {
    push(issues, 'judge', '必须是判定字对象');
    return null;
  }
  const before = issues.length;
  const atlas = validateRelativePath(value.atlas, 'judge.atlas', issues);
  const width = value.width;
  const height = value.height;
  if (!isFiniteNumber(width) || width <= 0) {
    push(issues, 'judge.width', '必须是正数');
  }
  if (!isFiniteNumber(height) || height <= 0) {
    push(issues, 'judge.height', '必须是正数');
  }
  if (!isRecord(value.regions)) {
    push(issues, 'judge.regions', '必须是判定字区域对象');
    return null;
  }
  const bounds =
    isFiniteNumber(width) && isFiniteNumber(height) && width > 0 && height > 0
      ? { width, height }
      : undefined;
  const regions = {} as Record<JudgeKind, PackRect>;
  for (const kind of JUDGE_KINDS) {
    const rect = validateRect(value.regions[kind], `judge.regions.${kind}`, issues, bounds);
    if (rect) {
      regions[kind] = rect;
    }
  }
  if (atlas && files.size > 0 && !files.has(atlas)) {
    push(issues, 'judge.atlas', '必须列在 files 中');
  }
  if (issues.length > before || !atlas || !bounds) {
    return null;
  }
  return { atlas, width: bounds.width, height: bounds.height, regions };
}

function validateRankLetters(
  value: unknown,
  files: Set<string>,
  issues: PackValidationIssue[],
): GameUiRankLetters | null {
  if (!isRecord(value)) {
    push(issues, 'rankLetters', '必须是 Rank 字母对象');
    return null;
  }
  const before = issues.length;
  const supportedRaw = value.supported;
  if (!Array.isArray(supportedRaw) || supportedRaw.length === 0) {
    push(issues, 'rankLetters.supported', '必须是非空数组');
    return null;
  }
  const supported: string[] = [];
  for (let i = 0; i < supportedRaw.length; i++) {
    const letter = supportedRaw[i];
    if (typeof letter !== 'string' || !RANK_LETTER_RE.test(letter)) {
      push(issues, `rankLetters.supported[${i}]`, '必须是小写字母档位标识');
      continue;
    }
    if (supported.includes(letter)) {
      push(issues, `rankLetters.supported[${i}]`, '档位不能重复');
      continue;
    }
    supported.push(letter);
  }
  if (!isRecord(value.files)) {
    push(issues, 'rankLetters.files', '必须是档位到文件路径的映射');
    return null;
  }
  const rankFiles: Record<string, string> = {};
  for (const letter of supported) {
    const file = validateRelativePath(value.files[letter], `rankLetters.files.${letter}`, issues);
    if (file) {
      rankFiles[letter] = file;
      if (files.size > 0 && !files.has(file)) {
        push(issues, `rankLetters.files.${letter}`, '必须列在 files 中');
      }
    }
  }
  return issues.length > before ? null : { supported, files: rankFiles };
}

function validateGameUi(
  raw: Record<string, unknown>,
  base: { schemaVersion: number; id: string; label: string; skinName?: (string | null)[] },
  issues: PackValidationIssue[],
): GameUiPackManifest | null {
  const before = issues.length;
  const filesRaw = raw.files;
  if (!Array.isArray(filesRaw) || filesRaw.length === 0) {
    push(issues, 'files', '必须是非空数组');
    return null;
  }
  const files: string[] = [];
  const seen = new Set<string>();
  for (let i = 0; i < filesRaw.length; i++) {
    const file = validateRelativePath(filesRaw[i], `files[${i}]`, issues);
    if (!file) {
      continue;
    }
    if (seen.has(file)) {
      push(issues, `files[${i}]`, '文件路径不能重复');
      continue;
    }
    seen.add(file);
    files.push(file);
  }

  let judge: GameUiJudge | null | undefined;
  if (raw.judge !== undefined) {
    judge = validateJudge(raw.judge, seen, issues);
  }
  let rankLetters: GameUiRankLetters | null | undefined;
  if (raw.rankLetters !== undefined) {
    rankLetters = validateRankLetters(raw.rankLetters, seen, issues);
  }

  if (issues.length > before) {
    return null;
  }
  return {
    ...base,
    category: 'game-ui',
    files,
    ...(judge ? { judge } : {}),
    ...(rankLetters ? { rankLetters } : {}),
  };
}

function validateKeySound(
  raw: Record<string, unknown>,
  base: { schemaVersion: number; id: string; label: string; skinName?: (string | null)[] },
  issues: PackValidationIssue[],
): KeySoundPackManifest | null {
  const before = issues.length;
  if (!isRecord(raw.samples)) {
    push(issues, 'samples', '必须是采样映射对象');
    return null;
  }
  const samplesRaw = raw.samples;
  const samples: Partial<KeySoundSamples> = {};
  for (const key of ['tap', 'slide', 'flick', 'skill'] as const) {
    const sample = validateRelativePath(samplesRaw[key], `samples.${key}`, issues);
    if (sample) {
      samples[key] = sample;
    }
  }
  if (!isRecord(samplesRaw.directional)) {
    push(issues, 'samples.directional', '必须是 1..3 档映射对象');
  } else {
    const directional: { 1: string; 2: string; 3: string } = { 1: '', 2: '', 3: '' };
    let directionalOk = true;
    for (const tier of ['1', '2', '3'] as const) {
      const sample = validateRelativePath(
        samplesRaw.directional[tier],
        `samples.directional.${tier}`,
        issues,
      );
      if (sample) {
        directional[tier] = sample;
      } else {
        directionalOk = false;
      }
    }
    if (directionalOk) {
      samples.directional = directional;
    }
  }
  for (const key of ['miss', 'great', 'good', 'stage', 'slideHoldLoop'] as const) {
    if (samplesRaw[key] === undefined) {
      continue;
    }
    const sample = validateRelativePath(samplesRaw[key], `samples.${key}`, issues);
    if (sample) {
      samples[key] = sample;
    }
  }

  if (issues.length > before) {
    return null;
  }
  return {
    ...base,
    category: 'keysound',
    samples: samples as KeySoundSamples,
  };
}

const KNOWN_TOP_LEVEL_KEYS = new Set<string>([
  ...COMMON_KEYS,
  ...Object.values(CATEGORY_KEYS).flat(),
]);

/**
 * 校验 `pack.json`。未知字段忽略（容忍上游新增字段）；
 * 已知但属于其它类别的字段 → 硬失败（类别与内容错放）。
 */
export function validatePackManifest(value: unknown): PackValidationResult {
  const issues: PackValidationIssue[] = [];
  if (!isRecord(value)) {
    return { ok: false, issues: [{ path: '', message: 'pack.json 根必须是对象' }] };
  }

  const schemaVersion = value.schemaVersion;
  if (
    typeof schemaVersion !== 'number' ||
    !Number.isFinite(schemaVersion) ||
    schemaVersion < 1
  ) {
    push(issues, 'schemaVersion', '必须是 1 或 1.x 版本号');
  } else if (Math.floor(schemaVersion) !== PACK_SCHEMA_VERSION) {
    push(issues, 'schemaVersion', `不支持的版本 major：${schemaVersion}（当前仅支持 ${PACK_SCHEMA_VERSION}）`);
  }

  const category = value.category;
  if (!isPackCategory(category)) {
    push(issues, 'category', '未知的资源包类别');
  }

  const id = value.id;
  if (!isSafePackId(id)) {
    push(issues, 'id', '必须是合法的包 id（字母数字开头，允许 . _ -）');
  }
  const label = value.label;
  if (typeof label !== 'string' || label.trim().length === 0) {
    push(issues, 'label', '必须是非空字符串');
  }
  const skinName = validateSkinName(value.skinName, issues);

  if (isPackCategory(category)) {
    const allowed = new Set<string>([...COMMON_KEYS, ...CATEGORY_KEYS[category]]);
    for (const key of Object.keys(value)) {
      if (KNOWN_TOP_LEVEL_KEYS.has(key) && !allowed.has(key)) {
        push(issues, key, '与当前类别不匹配（类别与内容错放）');
      }
    }
  }

  if (issues.length > 0 || !isPackCategory(category) || typeof id !== 'string' || typeof label !== 'string') {
    return { ok: false, issues };
  }

  const base = {
    schemaVersion: PACK_SCHEMA_VERSION,
    id,
    label,
    ...(skinName ? { skinName } : {}),
  };

  let manifest: PackManifest | null = null;
  switch (category) {
    case 'note-skin':
      manifest = validateNoteSkin(value, base, issues);
      break;
    case 'directional-flick':
      manifest = validateDirectionalFlick(value, base, issues);
      break;
    case 'fieldskin': {
      const field = validateRelativePath(value.field, 'field', issues);
      const playLine = validateRelativePath(value.playLine, 'playLine', issues);
      if (field && playLine) {
        manifest = { ...base, category, field, playLine } satisfies FieldSkinPackManifest;
      }
      break;
    }
    case 'bgskin': {
      const background = validateRelativePath(value.background, 'background', issues);
      if (background) {
        manifest = { ...base, category, background } satisfies BackgroundSkinPackManifest;
      }
      break;
    }
    case 'game-ui':
      manifest = validateGameUi(value, base, issues);
      break;
    case 'keysound':
      manifest = validateKeySound(value, base, issues);
      break;
  }

  if (!manifest || issues.length > 0) {
    return { ok: false, issues };
  }
  return { ok: true, manifest };
}
