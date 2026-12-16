import type { KeySoundSampleKind, PackAssetResolution, PackLoader } from '@/assets/packs';

/** 固定键音槽位（与 Rust `KeySoundId` 的 `repr(u8)` 顺序一致）。 */
export type KeySoundSampleSlot =
  | 'tap'
  | 'slide'
  | 'flick'
  | 'skill'
  | 'directional1'
  | 'directional2'
  | 'directional3'
  | 'miss'
  | 'great'
  | 'good'
  | 'stage';

export const KEY_SOUND_SLOT_IDS: Record<KeySoundSampleSlot, number> = {
  tap: 0,
  flick: 1,
  skill: 2,
  slide: 3,
  directional1: 4,
  directional2: 5,
  directional3: 6,
  miss: 7,
  great: 8,
  good: 9,
  stage: 10,
};

/** 全部固定槽位数量（用于冒烟面板摘要）。 */
export const KEY_SOUND_SLOT_COUNT = Object.keys(KEY_SOUND_SLOT_IDS).length;

/** 由桥接层注入，便于纯 TS 单测不依赖原生模块。 */
export interface KeySoundNativeLoader {
  /** 传空字符串表示清空槽位（静音）。 */
  loadKeySound(id: number, path: string): Promise<boolean>;
  /** 传空字符串表示不启用长条循环音（静音）。 */
  loadSlideHoldLoop(path: string): Promise<boolean>;
}

export interface KeySoundPackLoadResult {
  /** 当前 keysound 激活包 id；没有可用包时为 null。 */
  packId: string | null;
  /** 已成功注册的槽位。 */
  loaded: KeySoundSampleSlot[];
  /** 命中类别默认包（激活包缺件回退）的槽位。 */
  fallback: KeySoundSampleSlot[];
  /** 激活包与默认包均缺件、已显式清空为静音的槽位。 */
  placeholders: KeySoundSampleSlot[];
  errors: Array<{ slot: KeySoundSampleSlot | 'slideHoldLoop'; message: string }>;
  slideHoldLoop: 'loaded' | 'fallback' | 'placeholder' | 'error';
}

/** 必需采样（`miss`、`great`、`good`、`stage` 与 `slideHoldLoop` 可选，缺失时静音）。 */
const REQUIRED_SLOTS: readonly Exclude<KeySoundSampleSlot, 'miss' | 'great' | 'good' | 'stage'>[] = [
  'tap',
  'slide',
  'flick',
  'skill',
  'directional1',
  'directional2',
  'directional3',
];

/** 去掉 expo-file-system 的 `file://` 前缀，交给 Rust 的 `File::open` 直读。 */
export function toNativeAudioPath(uri: string): string {
  if (!uri.startsWith('file://')) {
    return uri;
  }
  const raw = uri.slice('file://'.length);
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

function resolveSample(
  loader: PackLoader,
  slot: KeySoundSampleSlot,
): Promise<PackAssetResolution> {
  if (slot === 'directional1') {
    return loader.resolveDirectionalKeySound(1);
  }
  if (slot === 'directional2') {
    return loader.resolveDirectionalKeySound(2);
  }
  if (slot === 'directional3') {
    return loader.resolveDirectionalKeySound(3);
  }
  return loader.resolveKeySoundSample(slot as KeySoundSampleKind);
}

type SampleLoadOutcome = 'loaded' | 'fallback' | 'placeholder' | 'error';

interface SampleLoadResult {
  outcome: SampleLoadOutcome;
  message?: string;
}

/**
 * 统一的“加载或清空”流程：缺件/失败时显式清空，避免上一个资源包的采样继续残留。
 */
async function loadOrClear(
  resolution: PackAssetResolution,
  load: (path: string) => Promise<boolean>,
  clear: () => Promise<boolean>,
): Promise<SampleLoadResult> {
  if (resolution.kind !== 'file') {
    try {
      await clear();
    } catch (error) {
      return { outcome: 'placeholder', message: describeError(error) };
    }
    return { outcome: 'placeholder' };
  }

  try {
    const ok = await load(toNativeAudioPath(resolution.uri));
    if (!ok) {
      await clear().catch(() => false);
      return { outcome: 'error', message: 'native loader rejected the sample' };
    }
    return { outcome: resolution.fromFallback ? 'fallback' : 'loaded' };
  } catch (error) {
    await clear().catch(() => false);
    return { outcome: 'error', message: describeError(error) };
  }
}

async function applySlot(
  loader: PackLoader,
  native: KeySoundNativeLoader,
  slot: KeySoundSampleSlot,
  result: KeySoundPackLoadResult,
): Promise<void> {
  const id = KEY_SOUND_SLOT_IDS[slot];
  const resolution = await resolveSample(loader, slot);
  const loaded = await loadOrClear(
    resolution,
    (path) => native.loadKeySound(id, path),
    () => native.loadKeySound(id, ''),
  );

  switch (loaded.outcome) {
    case 'loaded':
      result.loaded.push(slot);
      break;
    case 'fallback':
      result.loaded.push(slot);
      result.fallback.push(slot);
      break;
    case 'placeholder':
      result.placeholders.push(slot);
      if (loaded.message) {
        result.errors.push({ slot, message: loaded.message });
      }
      break;
    default:
      result.errors.push({ slot, message: loaded.message ?? 'unknown native error' });
      break;
  }
}

async function applySlideHoldLoop(
  loader: PackLoader,
  native: KeySoundNativeLoader,
  result: KeySoundPackLoadResult,
): Promise<void> {
  // 票面口径：`slideHoldLoop` 缺失时静默，不回退类别默认包（只有 `miss` 回退）。
  const resolution = await loader.resolveKeySoundSample('slideHoldLoop', {
    allowFallback: false,
  });
  const loaded = await loadOrClear(
    resolution,
    (path) => native.loadSlideHoldLoop(path),
    () => native.loadSlideHoldLoop(''),
  );

  result.slideHoldLoop = loaded.outcome;
  if (loaded.message) {
    result.errors.push({ slot: 'slideHoldLoop', message: loaded.message });
  }
}

/**
 * 把票 13 `PackLoader` 解析出的 keysound 包采样逐个装载到原生固定槽位（票 03 范围 5）。
 *
 * - 只消费 loader 返回的绝对路径，不重复解析 `pack.json`；
 * - 7 个必需采样缺失时显式清空槽位（静音），`miss` / `slideHoldLoop` 缺失同样静音；
 * - 包切换时再次调用即可：BGM 与主时钟在原生侧继续运行，不会被重建。
 */
export async function loadKeySoundPack(
  loader: PackLoader,
  native: KeySoundNativeLoader,
): Promise<KeySoundPackLoadResult> {
  const result: KeySoundPackLoadResult = {
    packId: null,
    loaded: [],
    fallback: [],
    placeholders: [],
    errors: [],
    slideHoldLoop: 'placeholder',
  };

  const pack = await loader.resolvePack('keysound');
  result.packId = pack?.id ?? null;

  for (const slot of REQUIRED_SLOTS) {
    await applySlot(loader, native, slot, result);
  }
  // `miss` / `great` / `good` / `stage` 为可选采样：票 13 loader 会先尝试激活包，再回退类别默认包；均缺失时静音。
  await applySlot(loader, native, 'miss', result);
  await applySlot(loader, native, 'great', result);
  await applySlot(loader, native, 'good', result);
  await applySlot(loader, native, 'stage', result);
  await applySlideHoldLoop(loader, native, result);

  return result;
}

function describeError(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
