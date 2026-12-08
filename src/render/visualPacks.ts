import type {
  BackgroundSkinPackManifest,
  DirectionalFlickPackManifest,
  FieldSkinPackManifest,
  GameUiPackManifest,
  JudgeKind,
  NoteSkinPackManifest,
  PackAssetResolution,
  PackInk,
  PackLoader,
  PackRect,
} from '@/assets/packs';

export interface NativeNoteSkinBundle {
  atlasPath: string | null;
  atlasWidth: number;
  atlasHeight: number;
  sprites: {
    tap: (PackRect | null)[];
    tapVirtual: (PackRect | null)[];
    flick: (PackRect | null)[];
    skill: (PackRect | null)[];
    long: (PackRect | null)[];
    flickTop: PackRect | null;
    slideAmong: PackRect | null;
  };
  bandPath: string | null;
  bandSpPath: string | null;
  simultaneousPath: string | null;
}

export interface NativeDirectionalFlickBundle {
  atlasPath: string | null;
  atlasWidth: number;
  atlasHeight: number;
  sprites: {
    dirL: (PackRect | null)[];
    dirR: (PackRect | null)[];
    flickTopL: PackRect | null;
    flickTopR: PackRect | null;
  };
  inkL: PackInk | null;
  inkR: PackInk | null;
  dirLInk: PackInk[];
  dirRInk: PackInk[];
}

export interface NativeFieldSkinBundle {
  fieldPath: string | null;
  playLinePath: string | null;
}

export interface NativeBackgroundSkinBundle {
  backgroundPath: string | null;
}

export interface NativeGameUiBundle {
  scoreBarPath: string | null;
  scoreFillPath: string | null;
  starFlowPath: string | null;
  lifeBarPath: string | null;
  pausePath: string | null;
  autoLivePath: string | null;
  comboPath: string | null;
  digitsPath: string | null;
  particlesPath: string | null;
  judge: {
    atlasPath: string | null;
    width: number;
    height: number;
    regions: Partial<Record<JudgeKind, PackRect>>;
  };
}

/**
 * 与 Rust `aao_render::VisualPackBundle` 一一对应的跨端资源包描述。
 * 只经票 13 `PackLoader` 解析，不重复读 `pack.json`，也不向 Rust 传图片二进制。
 */
export interface VisualPackBundle {
  noteSkin: NativeNoteSkinBundle;
  directionalFlick: NativeDirectionalFlickBundle;
  fieldSkin: NativeFieldSkinBundle;
  bgSkin: NativeBackgroundSkinBundle;
  gameUi: NativeGameUiBundle;
}

export function toNativeFilePath(uri: string): string {
  const raw = uri.startsWith('file://') ? uri.slice('file://'.length) : uri;
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

function resolvedPath(resolution: PackAssetResolution): string | null {
  return resolution.kind === 'file' ? toNativeFilePath(resolution.uri) : null;
}

async function resolveNoteSkin(loader: PackLoader): Promise<NativeNoteSkinBundle> {
  const pack = await loader.resolvePack('note-skin');
  const manifest =
    pack?.manifest.category === 'note-skin' ? (pack.manifest as NoteSkinPackManifest) : null;

  const [atlas, band, bandSp, simultaneous] = await Promise.all([
    loader.resolveAsset('note-skin', (m) => (m.category === 'note-skin' ? m.atlas.file : null)),
    loader.resolveAsset('note-skin', (m) => (m.category === 'note-skin' ? m.band.file : null)),
    loader.resolveAsset('note-skin', (m) =>
      m.category === 'note-skin' ? (m.bandSp?.file ?? null) : null,
    ),
    loader.resolveAsset('note-skin', (m) =>
      m.category === 'note-skin' ? (m.simultaneous?.file ?? null) : null,
    ),
  ]);

  const atlasManifest =
    atlas.kind === 'file' && atlas.pack.manifest.category === 'note-skin'
      ? (atlas.pack.manifest as NoteSkinPackManifest)
      : manifest;

  return {
    atlasPath: resolvedPath(atlas),
    atlasWidth: atlasManifest?.atlas.width ?? 0,
    atlasHeight: atlasManifest?.atlas.height ?? 0,
    sprites: atlasManifest
      ? {
          tap: atlasManifest.sprites.tap,
          tapVirtual: atlasManifest.sprites.tapVirtual,
          flick: atlasManifest.sprites.flick,
          skill: atlasManifest.sprites.skill,
          long: atlasManifest.sprites.long,
          flickTop: atlasManifest.sprites.flickTop,
          slideAmong: atlasManifest.sprites.slideAmong,
        }
      : {
          tap: [],
          tapVirtual: [],
          flick: [],
          skill: [],
          long: [],
          flickTop: null,
          slideAmong: null,
        },
    bandPath: resolvedPath(band),
    bandSpPath: resolvedPath(bandSp),
    simultaneousPath: resolvedPath(simultaneous),
  };
}

async function resolveDirectionalFlick(loader: PackLoader): Promise<NativeDirectionalFlickBundle> {
  const pack = await loader.resolvePack('directional-flick');
  const manifest =
    pack?.manifest.category === 'directional-flick'
      ? (pack.manifest as DirectionalFlickPackManifest)
      : null;

  const atlas = await loader.resolveAsset('directional-flick', (m) =>
    m.category === 'directional-flick' ? m.atlas.file : null,
  );
  const atlasManifest =
    atlas.kind === 'file' && atlas.pack.manifest.category === 'directional-flick'
      ? (atlas.pack.manifest as DirectionalFlickPackManifest)
      : manifest;

  return {
    atlasPath: resolvedPath(atlas),
    atlasWidth: atlasManifest?.atlas.width ?? 0,
    atlasHeight: atlasManifest?.atlas.height ?? 0,
    sprites: atlasManifest
      ? {
          dirL: atlasManifest.sprites.dirL,
          dirR: atlasManifest.sprites.dirR,
          flickTopL: atlasManifest.sprites.flickTopL,
          flickTopR: atlasManifest.sprites.flickTopR,
        }
      : {
          dirL: [],
          dirR: [],
          flickTopL: null,
          flickTopR: null,
        },
    inkL: atlasManifest?.inkL ?? null,
    inkR: atlasManifest?.inkR ?? null,
    dirLInk: extractDirectionalPerLaneInk(atlasManifest, 'l'),
    dirRInk: extractDirectionalPerLaneInk(atlasManifest, 'r'),
  };
}

async function resolveFieldSkin(loader: PackLoader): Promise<NativeFieldSkinBundle> {
  const [field, playLine] = await Promise.all([
    loader.resolveAsset('fieldskin', (m) =>
      m.category === 'fieldskin' ? (m as FieldSkinPackManifest).field : null,
    ),
    loader.resolveAsset('fieldskin', (m) =>
      m.category === 'fieldskin' ? (m as FieldSkinPackManifest).playLine : null,
    ),
  ]);
  return {
    fieldPath: resolvedPath(field),
    playLinePath: resolvedPath(playLine),
  };
}

async function resolveBgSkin(loader: PackLoader): Promise<NativeBackgroundSkinBundle> {
  const bg = await loader.resolveAsset('bgskin', (m) =>
    m.category === 'bgskin' ? (m as BackgroundSkinPackManifest).background : null,
  );
  return {
    backgroundPath: resolvedPath(bg),
  };
}

async function resolveGameUi(loader: PackLoader): Promise<NativeGameUiBundle> {
  const [
    scoreBar,
    scoreFill,
    starFlow,
    lifeBar,
    pause,
    autoLive,
    combo,
    digits,
    particles,
    judgeAtlas,
  ] = await Promise.all([
    loader.resolveAsset('game-ui', 'game-ui/hud/score-bar.png'),
    loader.resolveAsset('game-ui', 'game-ui/hud/score-fill.png'),
    loader.resolveAsset('game-ui', 'game-ui/hud/star-flow.png'),
    loader.resolveAsset('game-ui', 'game-ui/hud/life-bar.png'),
    loader.resolveAsset('game-ui', 'game-ui/hud/pause.png'),
    loader.resolveAsset('game-ui', 'game-ui/hud/auto-live.png'),
    loader.resolveAsset('game-ui', 'sim/sprites/jp/combo.png'),
    loader.resolveAsset('game-ui', 'sim/sprites/jp/digits.png'),
    loader.resolveAsset('game-ui', 'sim/sprites/jp/particles.png'),
    loader.resolveAsset('game-ui', (m) =>
      m.category === 'game-ui' ? ((m as GameUiPackManifest).judge?.atlas ?? null) : null,
    ),
  ]);

  const judgeManifest =
    judgeAtlas.kind === 'file' && judgeAtlas.pack.manifest.category === 'game-ui'
      ? (judgeAtlas.pack.manifest as GameUiPackManifest).judge
      : undefined;

  return {
    scoreBarPath: resolvedPath(scoreBar),
    scoreFillPath: resolvedPath(scoreFill),
    starFlowPath: resolvedPath(starFlow),
    lifeBarPath: resolvedPath(lifeBar),
    pausePath: resolvedPath(pause),
    autoLivePath: resolvedPath(autoLive),
    comboPath: resolvedPath(combo),
    digitsPath: resolvedPath(digits),
    particlesPath: resolvedPath(particles),
    judge: {
      atlasPath: resolvedPath(judgeAtlas),
      width: judgeManifest?.width ?? 0,
      height: judgeManifest?.height ?? 0,
      regions: judgeManifest?.regions ?? {},
    },
  };
}

/**
 * 通过票 13 `PackLoader` 解析全部 5 类视觉包路径与精灵/判定坐标，生成传给 Rust `aao-render` 的 JSON 包。
 */
export async function resolveVisualPackBundle(loader: PackLoader): Promise<VisualPackBundle> {
  const [noteSkin, directionalFlick, fieldSkin, bgSkin, gameUi] = await Promise.all([
    resolveNoteSkin(loader),
    resolveDirectionalFlick(loader),
    resolveFieldSkin(loader),
    resolveBgSkin(loader),
    resolveGameUi(loader),
  ]);

  return {
    noteSkin,
    directionalFlick,
    fieldSkin,
    bgSkin,
    gameUi,
  };
}

function extractDirectionalPerLaneInk(
  manifest: DirectionalFlickPackManifest | null,
  side: 'l' | 'r',
): PackInk[] {
  if (!manifest) return [];
  const sprites = side === 'l' ? manifest.sprites.dirL : manifest.sprites.dirR;
  const fallback = (side === 'l' ? manifest.inkL : manifest.inkR) ?? { inkLeft: 0, inkRight: 0 };
  return sprites.map((rect, lane) => {
    const box = manifest.ink[`note_flick_${side}_${lane}`];
    if (box && rect && rect.w > 0) {
      return {
        inkLeft: box.left / rect.w,
        inkRight: box.right / rect.w,
      };
    }
    return fallback;
  });
}
