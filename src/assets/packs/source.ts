import type { PackDiagnostic } from './diagnostics';
import { joinPackPath } from './paths';
import { PACK_CATEGORIES, PACK_FILE_NAME, type PackCategory, type PackManifest } from './types';
import { validatePackManifest } from './validate';

export type PackSourceKind = 'bundled' | 'zip' | 'http';

export interface PackDirectoryEntry {
  name: string;
  isDirectory: boolean;
}

/** 加载器需要的全部文件系统能力；RN 侧由 expo-file-system 适配器实现，测试用内存实现。 */
export interface PackFileSystem {
  readTextFile(uri: string): Promise<string>;
  exists(uri: string): Promise<boolean>;
  listDirectory(uri: string): Promise<PackDirectoryEntry[]>;
}

export interface PackRecord {
  sourceId: string;
  sourceKind: PackSourceKind;
  category: PackCategory;
  id: string;
  label: string;
  /** 包根绝对路径 / URI。 */
  rootUri: string;
  manifest: PackManifest;
}

export interface PackSource {
  readonly id: string;
  readonly kind: PackSourceKind;
  readonly label: string;
  isAvailable(): Promise<boolean>;
  listPacks(category?: PackCategory): Promise<PackRecord[]>;
  getPack(category: PackCategory, id: string): Promise<PackRecord | null>;
}

export interface BundledPackSourceOptions {
  fs: PackFileSystem;
  /** 原生 `ensureBundledPacks()` 返回的私有目录；null / 空串表示当前构建未内置素材。 */
  rootUri: string | null | (() => string | null | Promise<string | null>);
  id?: string;
  label?: string;
  onDiagnostic?: (diagnostic: PackDiagnostic) => void;
}

/**
 * `bundled` 只读来源：目录布局为 `<root>/<category>/<id>/pack.json`。
 * 包清单在读取时校验；非法包跳过并上报诊断，不阻塞其它包。
 */
export class BundledPackSource implements PackSource {
  readonly kind = 'bundled' as const;
  readonly id: string;
  readonly label: string;
  private readonly fs: PackFileSystem;
  private readonly root: BundledPackSourceOptions['rootUri'];
  private readonly onDiagnostic?: (diagnostic: PackDiagnostic) => void;
  private rootPromise: Promise<string | null> | null = null;
  private availabilityPromise: Promise<boolean> | null = null;
  private readonly packCache = new Map<string, PackRecord | null>();

  constructor(options: BundledPackSourceOptions) {
    this.fs = options.fs;
    this.root = options.rootUri;
    this.id = options.id ?? 'bundled';
    this.label = options.label ?? '内置资源包';
    this.onDiagnostic = options.onDiagnostic;
  }

  async isAvailable(): Promise<boolean> {
    if (!this.availabilityPromise) {
      this.availabilityPromise = (async () => {
        const root = await this.resolveRoot();
        if (!root) {
          return false;
        }
        try {
          return await this.fs.exists(root);
        } catch {
          return false;
        }
      })();
    }
    return this.availabilityPromise;
  }

  async listPacks(category?: PackCategory): Promise<PackRecord[]> {
    const root = await this.resolveRoot();
    if (!root) {
      return [];
    }
    const categories = category ? [category] : [...PACK_CATEGORIES];
    const records: PackRecord[] = [];
    for (const current of categories) {
      const categoryDir = joinPackPath(root, current);
      let entries: PackDirectoryEntry[];
      try {
        entries = await this.fs.listDirectory(categoryDir);
      } catch {
        continue;
      }
      for (const entry of entries) {
        if (!entry.isDirectory) {
          continue;
        }
        const record = await this.readPack(root, current, entry.name);
        if (record) {
          records.push(record);
        }
      }
    }
    records.sort((a, b) => (a.category === b.category ? a.id.localeCompare(b.id) : a.category.localeCompare(b.category)));
    return records;
  }

  async getPack(category: PackCategory, id: string): Promise<PackRecord | null> {
    const root = await this.resolveRoot();
    if (!root) {
      return null;
    }
    return this.readPack(root, category, id);
  }

  private resolveRoot(): Promise<string | null> {
    if (!this.rootPromise) {
      this.rootPromise = (async () => {
        try {
          const raw = typeof this.root === 'function' ? await this.root() : this.root;
          const trimmed = raw?.trim();
          return trimmed ? trimmed : null;
        } catch {
          return null;
        }
      })();
    }
    return this.rootPromise;
  }

  private async readPack(root: string, category: PackCategory, id: string): Promise<PackRecord | null> {
    const cacheKey = `${category}/${id}`;
    if (this.packCache.has(cacheKey)) {
      return this.packCache.get(cacheKey) ?? null;
    }
    const record = await this.readPackFromDisk(root, category, id);
    this.packCache.set(cacheKey, record);
    return record;
  }

  private async readPackFromDisk(root: string, category: PackCategory, id: string): Promise<PackRecord | null> {
    const rootUri = joinPackPath(root, category, id);
    let text: string;
    try {
      text = await this.fs.readTextFile(joinPackPath(rootUri, PACK_FILE_NAME));
    } catch {
      return null;
    }

    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch (error) {
      this.report({
        level: 'error',
        code: 'pack-invalid',
        category,
        sourceId: this.id,
        packId: id,
        message: `pack.json 不是合法 JSON：${error instanceof Error ? error.message : String(error)}`,
      });
      return null;
    }

    const result = validatePackManifest(parsed);
    if (!result.ok) {
      const detail = result.issues
        .slice(0, 3)
        .map((issue) => `${issue.path || '<root>'}: ${issue.message}`)
        .join('; ');
      this.report({
        level: 'error',
        code: 'pack-invalid',
        category,
        sourceId: this.id,
        packId: id,
        message: `pack.json 校验失败：${detail}`,
      });
      return null;
    }
    if (result.manifest.category !== category || result.manifest.id !== id) {
      this.report({
        level: 'error',
        code: 'pack-invalid',
        category,
        sourceId: this.id,
        packId: id,
        message: `pack.json 声明的类别/id（${result.manifest.category}/${result.manifest.id}）与目录不一致`,
      });
      return null;
    }

    return {
      sourceId: this.id,
      sourceKind: this.kind,
      category,
      id,
      label: result.manifest.label,
      rootUri,
      manifest: result.manifest,
    };
  }

  private report(diagnostic: PackDiagnostic): void {
    this.onDiagnostic?.(diagnostic);
  }
}
