/**
 * 资源包 v1（`pack.json`）类型定义。
 *
 * 包根约定（相对路径一律以包根为基准，禁止 `..` 越界）：
 * - `note-skin` / `directional-flick`：官方 `skins/<packId>/` 目录；
 * - `fieldskin`：官方 `sim/fieldskin/<server>/<packId>_rip/` 目录；
 * - `bgskin`：官方 `sim/bgskin/<server>/<packId>_rip/` 目录；
 * - `keysound`：键音包目录（`shared/` 采样随包自包含）；
 * - `game-ui`：assets 根（同时收 `game-ui/**` 与 `sim/sprites/jp/**`）。
 *
 * 包内文件名保持官方命名，桥接层不做重命名映射。
 */

export const PACK_SCHEMA_VERSION = 1;
export const PACK_FILE_NAME = 'pack.json';

export const PACK_CATEGORIES = [
  'note-skin',
  'directional-flick',
  'fieldskin',
  'bgskin',
  'game-ui',
  'keysound',
] as const;

export type PackCategory = (typeof PACK_CATEGORIES)[number];

export const JUDGE_KINDS = [
  'perfect',
  'great',
  'good',
  'bad',
  'miss',
  'slow',
  'fast',
  'auto',
] as const;

export type JudgeKind = (typeof JUDGE_KINDS)[number];

export interface PackRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PackAtlas {
  /** 相对包根的文件路径。 */
  file: string;
  width: number;
  height: number;
}

export interface PackInkBox {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface PackInk {
  inkLeft: number;
  inkRight: number;
}

export interface PackBase {
  schemaVersion: number;
  category: PackCategory;
  id: string;
  label: string;
  /** 官方命名五服原样 `[jp, en, tw, cn, kr]`；无官方名时可省略。 */
  skinName?: (string | null)[];
}

export interface NoteSkinSprites {
  /** 下标 = 轨道 0..6；缺精灵为 null。 */
  tap: (PackRect | null)[];
  tapVirtual: (PackRect | null)[];
  flick: (PackRect | null)[];
  skill: (PackRect | null)[];
  long: (PackRect | null)[];
  flickTop: PackRect | null;
  slideAmong: PackRect | null;
}

export interface NoteSkinPackManifest extends PackBase {
  category: 'note-skin';
  atlas: PackAtlas;
  sprites: NoteSkinSprites;
  ink: Record<string, PackInkBox>;
  band: PackAtlas;
  bandSp?: PackAtlas | null;
  simultaneous?: PackAtlas | null;
  /** 同编号配对的方向键包 id；无配对为 null / 省略。 */
  pairedDir?: string | null;
}

export interface DirectionalFlickSprites {
  dirL: (PackRect | null)[];
  dirR: (PackRect | null)[];
  flickTopL: PackRect | null;
  flickTopR: PackRect | null;
}

export interface DirectionalFlickPackManifest extends PackBase {
  category: 'directional-flick';
  atlas: PackAtlas;
  sprites: DirectionalFlickSprites;
  ink: Record<string, PackInkBox>;
  inkL?: PackInk;
  inkR?: PackInk;
}

export interface FieldSkinPackManifest extends PackBase {
  category: 'fieldskin';
  field: string;
  playLine: string;
}

export interface BackgroundSkinPackManifest extends PackBase {
  category: 'bgskin';
  background: string;
}

export interface GameUiJudge {
  atlas: string;
  width: number;
  height: number;
  regions: Record<JudgeKind, PackRect>;
}

export interface GameUiRankLetters {
  /** 本包实际提供的 Rank 字母档位；v1 内置包仅声明 `ss`。 */
  supported: string[];
  files: Record<string, string>;
}

export interface GameUiPackManifest extends PackBase {
  category: 'game-ui';
  /** 本包实际提供的文件（相对 assets 根），不要求完整 27 项。 */
  files: string[];
  judge?: GameUiJudge;
  rankLetters?: GameUiRankLetters;
}

export interface KeySoundSamples {
  tap: string;
  slide: string;
  flick: string;
  skill: string;
  directional: {
    1: string;
    2: string;
    3: string;
  };
  miss?: string;
  great?: string;
  good?: string;
  stage?: string;
  slideHoldLoop?: string;
}

export interface KeySoundPackManifest extends PackBase {
  category: 'keysound';
  samples: KeySoundSamples;
}

export type PackManifest =
  | NoteSkinPackManifest
  | DirectionalFlickPackManifest
  | FieldSkinPackManifest
  | BackgroundSkinPackManifest
  | GameUiPackManifest
  | KeySoundPackManifest;

export function isPackCategory(value: unknown): value is PackCategory {
  return typeof value === 'string' && (PACK_CATEGORIES as readonly string[]).includes(value);
}
