import type { PackDiagnostic, PackDiagnosticCode } from './diagnostics';
import { joinPackPath } from './paths';
import type { PackFileSystem, PackRecord, PackSource } from './source';
import type { PackCategory, PackManifest } from './types';
import { isSafePackRelativePath } from './validate';

export interface PackSelection {
  sourceId: string;
  category: PackCategory;
  id: string;
}

/** 从包元数据解析出要加载的包内相对路径；返回 null 表示该包不提供此逻辑资源。 */
export type PackAssetSelector = (manifest: PackManifest) => string | null | undefined;

export type PackAssetRequest = string | PackAssetSelector;

export interface ResolvedPackFile {
  kind: 'file';
  uri: string;
  relativePath: string;
  pack: PackRecord;
  /** true 表示命中的是类别默认包（激活包缺件后的回退）。 */
  fromFallback: boolean;
}

export interface PlaceholderPackAsset {
  kind: 'placeholder';
  category: PackCategory;
  relativePath: string | null;
  reason: 'no-pack' | 'file-missing' | 'invalid-path';
  fromFallback: boolean;
}

export type PackAssetResolution = ResolvedPackFile | PlaceholderPackAsset;

export interface PackResolveOptions {
  /**
   * 是否允许回退到类别默认包（默认 `true`）。
   * 键音 `slideHoldLoop` 等“缺失即静默”的可选采样应传 `false`。
   */
  allowFallback?: boolean;
}

export type KeySoundSampleKind =
  | 'tap'
  | 'slide'
  | 'flick'
  | 'skill'
  | 'miss'
  | 'great'
  | 'good'
  | 'stage'
  | 'slideHoldLoop';

export interface PackLoaderOptions {
  sources: PackSource[];
  fs: PackFileSystem;
  selections?: Partial<Record<PackCategory, PackSelection>>;
  defaultPacks?: Partial<Record<PackCategory, PackSelection>>;
  maxDiagnostics?: number;
}

interface Candidate {
  selection: PackSelection;
  fromFallback: boolean;
}

const DEFAULT_MAX_DIAGNOSTICS = 200;

/**
 * 资源包唯一加载器：校验后的来源 + 激活选择 → 绝对文件路径。
 *
 * 缺件回退链：激活包 → 类别默认包 → placeholder（由 03/04 渲染为静音 / 1×1 色块）。
 * loader 本身不读纹理/采样，也不向 Rust 传二进制，只交出路径与元数据。
 */
export class PackLoader {
  private readonly sources = new Map<string, PackSource>();
  private readonly fs: PackFileSystem;
  private readonly selections: Partial<Record<PackCategory, PackSelection>>;
  private readonly defaultPacks: Partial<Record<PackCategory, PackSelection>>;
  private readonly maxDiagnostics: number;
  private readonly diagnostics: PackDiagnostic[] = [];

  constructor(options: PackLoaderOptions) {
    for (const source of options.sources) {
      if (this.sources.has(source.id)) {
        throw new Error(`重复的资源包来源 id: ${source.id}`);
      }
      this.sources.set(source.id, source);
    }
    this.fs = options.fs;
    this.selections = { ...(options.selections ?? {}) };
    this.defaultPacks = { ...(options.defaultPacks ?? {}) };
    this.maxDiagnostics = options.maxDiagnostics ?? DEFAULT_MAX_DIAGNOSTICS;
  }

  setSelection(category: PackCategory, selection: PackSelection | null): void {
    if (selection) {
      this.selections[category] = { ...selection, category };
    } else {
      delete this.selections[category];
    }
  }

  getSelection(category: PackCategory): PackSelection | null {
    return this.selections[category] ?? null;
  }

  setDefaultPack(category: PackCategory, selection: PackSelection | null): void {
    if (selection) {
      this.defaultPacks[category] = { ...selection, category };
    } else {
      delete this.defaultPacks[category];
    }
  }

  getDiagnostics(): readonly PackDiagnostic[] {
    return this.diagnostics;
  }

  clearDiagnostics(): void {
    this.diagnostics.length = 0;
  }

  /** 解析当前激活包（缺省时回落类别默认包）；只返回通过校验的包。 */
  async resolvePack(category: PackCategory): Promise<PackRecord | null> {
    for (const candidate of this.candidates(category)) {
      const pack = await this.resolveCandidatePack(category, candidate);
      if (pack) {
        return pack;
      }
    }
    return null;
  }

  /**
   * 解析一个包内资源。
   * - 传相对路径：激活包与默认包都按同一路径查找（适用于固定路径，如 `game-ui/...`）。
   * - 传 selector：每个候选包各自从自己的元数据算出路径（适用于可选字段 / 键音采样等）。
   */
  async resolveAsset(
    category: PackCategory,
    request: PackAssetRequest,
    options?: PackResolveOptions,
  ): Promise<PackAssetResolution> {
    const allowFallback = options?.allowFallback ?? true;
    const requestedPath = typeof request === 'string' ? request : null;
    if (requestedPath !== null && !isSafePackRelativePath(requestedPath)) {
      this.report(
        'error',
        'invalid-path',
        category,
        null,
        `非法的包内相对路径：${requestedPath}`,
        requestedPath,
      );
      return {
        kind: 'placeholder',
        category,
        relativePath: requestedPath,
        reason: 'invalid-path',
        fromFallback: false,
      };
    }

    let sawPack = false;
    let lastRelativePath: string | null = requestedPath;
    for (const candidate of this.candidates(category, allowFallback)) {
      const pack = await this.resolveCandidatePack(category, candidate);
      if (!pack) {
        continue;
      }
      sawPack = true;

      const relativePath = typeof request === 'string' ? request : request(pack.manifest);
      if (!relativePath) {
        this.report(
          'warn',
          'file-missing',
          category,
          candidate,
          '该包未声明此逻辑资源',
        );
        continue;
      }
      lastRelativePath = relativePath;
      if (!isSafePackRelativePath(relativePath)) {
        this.report(
          'error',
          'invalid-path',
          category,
          candidate,
          `pack.json 中的路径非法：${relativePath}`,
          relativePath,
        );
        continue;
      }

      const uri = joinPackPath(pack.rootUri, relativePath);
      let exists = false;
      try {
        exists = await this.fs.exists(uri);
      } catch {
        exists = false;
      }
      if (exists) {
        return {
          kind: 'file',
          uri,
          relativePath,
          pack,
          fromFallback: candidate.fromFallback,
        };
      }
      this.report('warn', 'file-missing', category, candidate, '声明的文件不存在', relativePath);
    }

    const reason = sawPack ? 'file-missing' : 'no-pack';
    this.report(
      'warn',
      'placeholder',
      category,
      null,
      sawPack ? '激活包与默认包均缺件，使用 placeholder' : '未找到可用资源包，使用 placeholder',
      lastRelativePath ?? undefined,
    );
    return {
      kind: 'placeholder',
      category,
      relativePath: lastRelativePath,
      reason,
      fromFallback: this.candidates(category, allowFallback).some(
        (candidate) => candidate.fromFallback,
      ),
    };
  }

  async resolveKeySoundSample(
    kind: KeySoundSampleKind,
    options?: PackResolveOptions,
  ): Promise<PackAssetResolution> {
    return this.resolveAsset(
      'keysound',
      (manifest) =>
        manifest.category === 'keysound' ? (manifest.samples[kind] ?? null) : null,
      options,
    );
  }

  async resolveDirectionalKeySound(tier: 1 | 2 | 3): Promise<PackAssetResolution> {
    return this.resolveAsset('keysound', (manifest) =>
      manifest.category === 'keysound' ? (manifest.samples.directional[tier] ?? null) : null,
    );
  }

  private candidates(category: PackCategory, allowFallback = true): Candidate[] {
    const candidates: Candidate[] = [];
    const selected = this.selections[category];
    if (selected) {
      candidates.push({ selection: selected, fromFallback: false });
    }
    const fallback = this.defaultPacks[category];
    if (
      allowFallback &&
      fallback &&
      (!selected || fallback.sourceId !== selected.sourceId || fallback.id !== selected.id)
    ) {
      candidates.push({ selection: fallback, fromFallback: true });
    }
    return candidates;
  }

  private async resolveCandidatePack(
    category: PackCategory,
    candidate: Candidate,
  ): Promise<PackRecord | null> {
    const source = this.sources.get(candidate.selection.sourceId);
    if (!source) {
      this.report('error', 'source-not-found', category, candidate, `资源来源不存在：${candidate.selection.sourceId}`);
      return null;
    }
    if (!(await this.sourceAvailable(source, category, candidate))) {
      return null;
    }
    const pack = await source.getPack(category, candidate.selection.id);
    if (!pack) {
      this.report(
        'warn',
        'pack-missing',
        category,
        candidate,
        candidate.fromFallback ? '默认包不存在或未通过校验' : '激活包不存在或未通过校验',
      );
      return null;
    }
    return pack;
  }

  private async sourceAvailable(
    source: PackSource,
    category: PackCategory,
    candidate: Candidate,
  ): Promise<boolean> {
    let available = false;
    try {
      available = await source.isAvailable();
    } catch {
      available = false;
    }
    if (!available) {
      this.report(
        'warn',
        'source-unavailable',
        category,
        candidate,
        `资源来源当前不可用：${source.id}`,
      );
    }
    return available;
  }

  private report(
    level: PackDiagnostic['level'],
    code: PackDiagnosticCode,
    category: PackCategory,
    candidate: Candidate | null,
    message: string,
    relativePath?: string,
  ): void {
    this.diagnostics.push({
      level,
      code,
      category,
      message,
      ...(candidate ? { sourceId: candidate.selection.sourceId, packId: candidate.selection.id } : {}),
      ...(relativePath ? { relativePath } : {}),
    });
    if (this.diagnostics.length > this.maxDiagnostics) {
      this.diagnostics.splice(0, this.diagnostics.length - this.maxDiagnostics);
    }
  }
}

/** 官方快照里的默认包 id（dev / 首次启动选择用；外部来源的默认包由票 08 定义）。 */
export const BUNDLED_DEFAULT_PACK_IDS: Record<PackCategory, string> = {
  'note-skin': 'skin00',
  'directional-flick': 'directionalflickskin00',
  fieldskin: 'skin00',
  bgskin: 'skin00',
  'game-ui': 'default',
  keysound: 'skin00',
};

export function createBundledSelections(
  sourceId = 'bundled',
): Partial<Record<PackCategory, PackSelection>> {
  const selections: Partial<Record<PackCategory, PackSelection>> = {};
  for (const [category, id] of Object.entries(BUNDLED_DEFAULT_PACK_IDS) as [
    PackCategory,
    string,
  ][]) {
    selections[category] = { sourceId, category, id };
  }
  return selections;
}
