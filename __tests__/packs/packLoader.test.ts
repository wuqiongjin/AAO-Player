import { readFileSync } from 'node:fs';
import path from 'node:path';

import {
  BundledPackSource,
  PackLoader,
  joinPackPath,
  validatePackManifest,
  type KeySoundPackManifest,
  type PackCategory,
  type PackDirectoryEntry,
  type PackFileSystem,
  type PackManifest,
} from '@/assets/packs';

const FIXTURE_ROOT = path.join(__dirname, '../../src/assets/packs/__fixtures__');

class MemoryFileSystem implements PackFileSystem {
  private readonly files = new Map<string, string>();
  private readonly dirs = new Set<string>();

  addText(uri: string, text: string): void {
    this.files.set(uri, text);
    this.addParents(uri);
  }

  addFile(uri: string): void {
    this.addText(uri, '');
  }

  async readTextFile(uri: string): Promise<string> {
    const value = this.files.get(uri);
    if (value === undefined) {
      throw new Error(`ENOENT: ${uri}`);
    }
    return value;
  }

  async exists(uri: string): Promise<boolean> {
    return this.files.has(uri) || this.dirs.has(uri);
  }

  async listDirectory(uri: string): Promise<PackDirectoryEntry[]> {
    if (!this.dirs.has(uri)) {
      throw new Error(`ENOENT: ${uri}`);
    }
    const prefix = `${uri}/`;
    const entries = new Map<string, boolean>();
    for (const file of this.files.keys()) {
      if (!file.startsWith(prefix)) {
        continue;
      }
      const rest = file.slice(prefix.length);
      const name = rest.split('/')[0];
      if (name) {
        entries.set(name, this.dirs.has(`${prefix}${name}`));
      }
    }
    for (const dir of this.dirs) {
      if (!dir.startsWith(prefix)) {
        continue;
      }
      const rest = dir.slice(prefix.length);
      const name = rest.split('/')[0];
      if (name) {
        entries.set(name, true);
      }
    }
    return [...entries.entries()].map(([name, isDirectory]) => ({ name, isDirectory }));
  }

  private addParents(uri: string): void {
    const parts = uri.split('/').filter(Boolean);
    let current = uri.startsWith('/') ? '' : '';
    for (let i = 0; i < parts.length - 1; i++) {
      current += `/${parts[i]}`;
      this.dirs.add(current);
    }
  }
}

function fixture(category: PackCategory, overrides: Record<string, unknown> = {}): PackManifest {
  const raw = JSON.parse(readFileSync(path.join(FIXTURE_ROOT, category, 'pack.json'), 'utf8')) as Record<
    string,
    unknown
  >;
  Object.assign(raw, overrides);
  const result = validatePackManifest(raw);
  if (!result.ok) {
    throw new Error(`fixture invalid: ${result.issues.map((issue) => issue.path).join(',')}`);
  }
  return result.manifest;
}

function writePack(
  fs: MemoryFileSystem,
  root: string,
  category: PackCategory,
  id: string,
  manifest: PackManifest,
): string {
  const packRoot = joinPackPath(root, category, id);
  fs.addText(joinPackPath(packRoot, 'pack.json'), JSON.stringify({ ...manifest, id }));
  return packRoot;
}

describe('PackLoader 来源与回退', () => {
  it('按激活选择解析出绝对路径', async () => {
    const fs = new MemoryFileSystem();
    const skin01 = fixture('note-skin', { id: 'skin01' });
    writePack(fs, '/bundled', 'note-skin', 'skin01', skin01);
    fs.addFile('/bundled/note-skin/skin01/RhythmGameSprites.png');
    writePack(fs, '/bundled', 'note-skin', 'skin00', fixture('note-skin', { id: 'skin00' }));
    fs.addFile('/bundled/note-skin/skin00/RhythmGameSprites.png');

    const loader = new PackLoader({
      fs,
      sources: [new BundledPackSource({ fs, rootUri: '/bundled' })],
      selections: {
        'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin01' },
      },
      defaultPacks: {
        'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin00' },
      },
    });

    const resolved = await loader.resolveAsset('note-skin', (manifest) =>
      manifest.category === 'note-skin' ? manifest.atlas.file : null,
    );
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.uri).toBe('/bundled/note-skin/skin01/RhythmGameSprites.png');
      expect(resolved.pack.id).toBe('skin01');
      expect(resolved.fromFallback).toBe(false);
    }
  });

  it('激活包缺件时回退类别默认包', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, '/bundled', 'note-skin', 'skin01', fixture('note-skin', { id: 'skin01' }));
    writePack(fs, '/bundled', 'note-skin', 'skin00', fixture('note-skin', { id: 'skin00' }));
    fs.addFile('/bundled/note-skin/skin00/RhythmGameSprites.png');

    const loader = new PackLoader({
      fs,
      sources: [new BundledPackSource({ fs, rootUri: '/bundled' })],
      selections: {
        'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin01' },
      },
      defaultPacks: {
        'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin00' },
      },
    });

    const resolved = await loader.resolveAsset('note-skin', 'RhythmGameSprites.png');
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.uri).toBe('/bundled/note-skin/skin00/RhythmGameSprites.png');
      expect(resolved.pack.id).toBe('skin00');
      expect(resolved.fromFallback).toBe(true);
    }
    expect(loader.getDiagnostics().some((diagnostic) => diagnostic.code === 'file-missing')).toBe(true);
  });

  it('激活包与默认包都缺件时返回 placeholder 并记录诊断', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, '/bundled', 'bgskin', 'skin01', fixture('bgskin', { id: 'skin01' }));
    writePack(fs, '/bundled', 'bgskin', 'skin00', fixture('bgskin', { id: 'skin00' }));

    const loader = new PackLoader({
      fs,
      sources: [new BundledPackSource({ fs, rootUri: '/bundled' })],
      selections: { bgskin: { sourceId: 'bundled', category: 'bgskin', id: 'skin01' } },
      defaultPacks: { bgskin: { sourceId: 'bundled', category: 'bgskin', id: 'skin00' } },
    });

    const resolved = await loader.resolveAsset('bgskin', 'liveBG_normal.png');
    expect(resolved.kind).toBe('placeholder');
    if (resolved.kind === 'placeholder') {
      expect(resolved.reason).toBe('file-missing');
    }
    const codes = loader.getDiagnostics().map((diagnostic) => diagnostic.code);
    expect(codes).toContain('file-missing');
    expect(codes).toContain('placeholder');
  });

  it('来源不可用时回退到默认包来源', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, '/bundled', 'fieldskin', 'skin00', fixture('fieldskin', { id: 'skin00' }));
    fs.addFile('/bundled/fieldskin/skin00/bg_line_rhythm.png');

    const missingSource: import('@/assets/packs').PackSource = {
      id: 'external',
      kind: 'zip',
      label: 'External',
      isAvailable: async () => false,
      listPacks: async () => [],
      getPack: async () => null,
    };

    const loader = new PackLoader({
      fs,
      sources: [missingSource, new BundledPackSource({ fs, rootUri: '/bundled' })],
      selections: { fieldskin: { sourceId: 'external', category: 'fieldskin', id: 'skin00' } },
      defaultPacks: { fieldskin: { sourceId: 'bundled', category: 'fieldskin', id: 'skin00' } },
    });

    const resolved = await loader.resolveAsset('fieldskin', 'bg_line_rhythm.png');
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.uri).toBe('/bundled/fieldskin/skin00/bg_line_rhythm.png');
      expect(resolved.fromFallback).toBe(true);
    }
    expect(loader.getDiagnostics().some((diagnostic) => diagnostic.code === 'source-unavailable')).toBe(true);
  });

  it('多来源同名包按激活来源优先', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, '/primary', 'fieldskin', 'skin00', fixture('fieldskin', { id: 'skin00' }));
    fs.addFile('/primary/fieldskin/skin00/bg_line_rhythm.png');
    writePack(fs, '/fallback', 'fieldskin', 'skin00', fixture('fieldskin', { id: 'skin00' }));
    fs.addFile('/fallback/fieldskin/skin00/bg_line_rhythm.png');

    const loader = new PackLoader({
      fs,
      sources: [
        new BundledPackSource({ fs, rootUri: '/primary', id: 'primary' }),
        new BundledPackSource({ fs, rootUri: '/fallback', id: 'fallback' }),
      ],
      selections: { fieldskin: { sourceId: 'primary', category: 'fieldskin', id: 'skin00' } },
      defaultPacks: { fieldskin: { sourceId: 'fallback', category: 'fieldskin', id: 'skin00' } },
    });

    const resolved = await loader.resolveAsset('fieldskin', 'bg_line_rhythm.png');
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.uri).toBe('/primary/fieldskin/skin00/bg_line_rhythm.png');
      expect(resolved.fromFallback).toBe(false);
    }
  });

  it('键音按逻辑采样回退，允许默认包使用不同文件名', async () => {
    const fs = new MemoryFileSystem();
    const activeSamples = fixture('keysound', { id: 'skin01' });
    writePack(fs, '/bundled', 'keysound', 'skin01', activeSamples);
    fs.addFile('/bundled/keysound/skin01/perfect.mp3');
    fs.addFile('/bundled/keysound/skin01/flick.mp3');
    fs.addFile('/bundled/keysound/skin01/shared/SE_RHYTHM_TAP_SKILL.mp3');
    fs.addFile('/bundled/keysound/skin01/shared/directional_fl.mp3');
    fs.addFile('/bundled/keysound/skin01/shared/directional_fl_2.mp3');
    fs.addFile('/bundled/keysound/skin01/shared/directional_fl_3.mp3');
    // miss.mp3 故意缺失

    const defaultSamples = fixture('keysound', {
      id: 'aao-default',
      samples: {
        ...(fixture('keysound') as KeySoundPackManifest).samples,
        miss: 'sounds/fallback-miss.mp3',
      },
    });
    writePack(fs, '/bundled', 'keysound', 'aao-default', defaultSamples);
    fs.addFile('/bundled/keysound/aao-default/sounds/fallback-miss.mp3');

    const loader = new PackLoader({
      fs,
      sources: [new BundledPackSource({ fs, rootUri: '/bundled' })],
      selections: { keysound: { sourceId: 'bundled', category: 'keysound', id: 'skin01' } },
      defaultPacks: { keysound: { sourceId: 'bundled', category: 'keysound', id: 'aao-default' } },
    });

    const resolved = await loader.resolveKeySoundSample('miss');
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.uri).toBe('/bundled/keysound/aao-default/sounds/fallback-miss.mp3');
      expect(resolved.relativePath).toBe('sounds/fallback-miss.mp3');
      expect(resolved.fromFallback).toBe(true);
    }

    const optionalMissing = await loader.resolveKeySoundSample('slideHoldLoop');
    expect(optionalMissing.kind).toBe('placeholder');
  });

  it('非法请求路径直接 placeholder，不抛错', async () => {
    const fs = new MemoryFileSystem();
    const loader = new PackLoader({
      fs,
      sources: [new BundledPackSource({ fs, rootUri: '/bundled' })],
    });

    const resolved = await loader.resolveAsset('note-skin', '../escape.png');
    expect(resolved.kind).toBe('placeholder');
    if (resolved.kind === 'placeholder') {
      expect(resolved.reason).toBe('invalid-path');
    }
    expect(
      loader.getDiagnostics().some((diagnostic) => diagnostic.code === 'invalid-path'),
    ).toBe(true);
  });

  it('目录与 pack.json 声明不一致时跳过该包并回退', async () => {
    const fs = new MemoryFileSystem();
    // 目录是 skin01，但 pack.json 声明 skin00
    fs.addText(
      '/bundled/note-skin/skin01/pack.json',
      JSON.stringify(fixture('note-skin', { id: 'skin00' })),
    );
    fs.addFile('/bundled/note-skin/skin01/RhythmGameSprites.png');
    writePack(fs, '/bundled', 'note-skin', 'skin00', fixture('note-skin', { id: 'skin00' }));
    fs.addFile('/bundled/note-skin/skin00/RhythmGameSprites.png');

    const sourceDiagnostics: import('@/assets/packs').PackDiagnostic[] = [];
    const loader = new PackLoader({
      fs,
      sources: [
        new BundledPackSource({
          fs,
          rootUri: '/bundled',
          onDiagnostic: (diagnostic) => sourceDiagnostics.push(diagnostic),
        }),
      ],
      selections: { 'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin01' } },
      defaultPacks: { 'note-skin': { sourceId: 'bundled', category: 'note-skin', id: 'skin00' } },
    });

    const resolved = await loader.resolveAsset('note-skin', 'RhythmGameSprites.png');
    expect(resolved.kind).toBe('file');
    if (resolved.kind === 'file') {
      expect(resolved.pack.id).toBe('skin00');
      expect(resolved.fromFallback).toBe(true);
    }
    expect(sourceDiagnostics.some((diagnostic) => diagnostic.code === 'pack-invalid')).toBe(true);
  });
});
