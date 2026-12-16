import { readFileSync } from 'node:fs';
import path from 'node:path';

import {
  BundledPackSource,
  PackLoader,
  type PackCategory,
  type PackDirectoryEntry,
  type PackFileSystem,
} from '@/assets/packs';
import {
  KEY_SOUND_SLOT_IDS,
  loadKeySoundPack,
  toNativeAudioPath,
  type KeySoundNativeLoader,
} from '@/audio/keySoundPack';

const FIXTURE_PATH = path.join(
  __dirname,
  '../../src/assets/packs/__fixtures__/keysound/pack.json',
);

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

  remove(uri: string): void {
    this.files.delete(uri);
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
      const name = file.slice(prefix.length).split('/')[0];
      if (name) {
        entries.set(name, this.dirs.has(`${prefix}${name}`));
      }
    }
    for (const dir of this.dirs) {
      if (!dir.startsWith(prefix)) {
        continue;
      }
      const name = dir.slice(prefix.length).split('/')[0];
      if (name) {
        entries.set(name, true);
      }
    }
    return [...entries.entries()].map(([name, isDirectory]) => ({ name, isDirectory }));
  }

  private addParents(uri: string): void {
    const parts = uri.split('/').filter(Boolean);
    let current = '';
    for (let i = 0; i < parts.length - 1; i += 1) {
      current += `/${parts[i]}`;
      this.dirs.add(current);
    }
  }
}

interface RecordedNative {
  native: KeySoundNativeLoader;
  keyCalls: Array<{ id: number; path: string }>;
  loopCalls: string[];
}

function createNative(accept = true): RecordedNative {
  const keyCalls: Array<{ id: number; path: string }> = [];
  const loopCalls: string[] = [];
  return {
    keyCalls,
    loopCalls,
    native: {
      async loadKeySound(id, audioPath) {
        keyCalls.push({ id, path: audioPath });
        return accept || audioPath === '';
      },
      async loadSlideHoldLoop(audioPath) {
        loopCalls.push(audioPath);
        return accept || audioPath === '';
      },
    },
  };
}

function baseManifest(): Record<string, unknown> {
  return JSON.parse(readFileSync(FIXTURE_PATH, 'utf8')) as Record<string, unknown>;
}

function writePack(
  fs: MemoryFileSystem,
  id: string,
  options: {
    samples?: Record<string, unknown>;
    omitSamples?: string[];
    files?: Record<string, boolean>;
  } = {},
): void {
  const base = baseManifest();
  const samples = {
    ...(base.samples as Record<string, unknown>),
    ...(options.samples ?? {}),
  };
  for (const key of options.omitSamples ?? []) {
    delete samples[key];
  }

  const packRoot = `/bundled/keysound/${id}`;
  fs.addText(
    `${packRoot}/pack.json`,
    JSON.stringify({ ...base, id, category: 'keysound', samples }),
  );

  const defaultFiles = {
    'perfect.mp3': true,
    'flick.mp3': true,
    'shared/SE_RHYTHM_TAP_SKILL.mp3': true,
    'shared/directional_fl.mp3': true,
    'shared/directional_fl_2.mp3': true,
    'shared/directional_fl_3.mp3': true,
    'great.mp3': true,
    'good.mp3': true,
    'game_button.mp3': true,
    'slide_hold_loop.mp3': true,
  };
  for (const [relative, present] of Object.entries({ ...defaultFiles, ...(options.files ?? {}) })) {
    if (present) {
      fs.addFile(`${packRoot}/${relative}`);
    } else {
      fs.remove(`${packRoot}/${relative}`);
    }
  }
}

function createLoader(
  fs: MemoryFileSystem,
  activeId: string,
  defaultId?: string,
): PackLoader {
  const source = new BundledPackSource({ fs, rootUri: '/bundled' });
  return new PackLoader({
    fs,
    sources: [source],
    selections: {
      keysound: { sourceId: 'bundled', category: 'keysound' as PackCategory, id: activeId },
    },
    defaultPacks: defaultId
      ? {
          keysound: {
            sourceId: 'bundled',
            category: 'keysound' as PackCategory,
            id: defaultId,
          },
        }
      : undefined,
  });
}

describe('loadKeySoundPack（票 03 真实键音包消费）', () => {
  it('装载 7 个必需采样，并把缺失的 miss / great / good / stage / slideHoldLoop 显式清空为静音', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', { omitSamples: ['miss', 'great', 'good', 'stage', 'slideHoldLoop'] });
    const loader = createLoader(fs, 'skin00');
    const recorded = createNative();

    const result = await loadKeySoundPack(loader, recorded.native);

    expect(result.packId).toBe('skin00');
    expect(result.loaded).toEqual([
      'tap',
      'slide',
      'flick',
      'skill',
      'directional1',
      'directional2',
      'directional3',
    ]);
    expect(result.placeholders).toEqual(['miss', 'great', 'good', 'stage']);
    expect(result.slideHoldLoop).toBe('placeholder');
    expect(result.errors).toEqual([]);

    // miss / great / good / stage 槽位收到清空命令（空字符串），其余槽位拿到包内绝对路径。
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.miss, path: '' });
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.great, path: '' });
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.good, path: '' });
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.stage, path: '' });
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.tap,
      path: '/bundled/keysound/skin00/perfect.mp3',
    });
    expect(recorded.loopCalls).toEqual(['']);
  });

  it('装载 great / good 判定音与 slideHoldLoop 长条循环音', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', { files: { 'miss.mp3': true } });
    const loader = createLoader(fs, 'skin00');
    const recorded = createNative();

    const result = await loadKeySoundPack(loader, recorded.native);

    expect(result.loaded).toContain('great');
    expect(result.loaded).toContain('good');
    expect(result.loaded).toContain('stage');
    expect(result.placeholders).toEqual([]);
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.great,
      path: '/bundled/keysound/skin00/great.mp3',
    });
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.good,
      path: '/bundled/keysound/skin00/good.mp3',
    });
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.stage,
      path: '/bundled/keysound/skin00/game_button.mp3',
    });
    expect(result.slideHoldLoop).toBe('loaded');
    expect(recorded.loopCalls).toEqual(['/bundled/keysound/skin00/slide_hold_loop.mp3']);
  });

  it('miss / great / good / stage 缺失时回退类别默认包，并标记 fromFallback', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', { omitSamples: ['miss', 'great', 'good', 'stage', 'slideHoldLoop'] });
    writePack(fs, 'original', {});
    fs.addFile('/bundled/keysound/original/miss.mp3');
    const loader = createLoader(fs, 'skin00', 'original');
    const recorded = createNative();

    const result = await loadKeySoundPack(loader, recorded.native);

    expect(result.loaded).toContain('miss');
    expect(result.loaded).toContain('great');
    expect(result.loaded).toContain('good');
    expect(result.loaded).toContain('stage');
    expect(result.fallback).toEqual(['miss', 'great', 'good', 'stage']);
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.miss,
      path: '/bundled/keysound/original/miss.mp3',
    });
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.great,
      path: '/bundled/keysound/original/great.mp3',
    });
    expect(recorded.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.good,
      path: '/bundled/keysound/original/good.mp3',
    });
    // 票面口径：slideHoldLoop 只取激活包，缺失即静默，不走默认包回退。
    expect(result.slideHoldLoop).toBe('placeholder');
    expect(recorded.loopCalls).toEqual(['']);
  });

  it('必需采样文件缺失时清空槽位并记录 placeholder，不抛错', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', {
      omitSamples: ['miss', 'great', 'good', 'slideHoldLoop'],
      files: { 'flick.mp3': false },
    });
    const loader = createLoader(fs, 'skin00');
    const recorded = createNative();

    const result = await loadKeySoundPack(loader, recorded.native);

    expect(result.placeholders).toContain('flick');
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.flick, path: '' });
  });

  it('原生拒绝采样时记录错误并回退到清空，避免旧包采样残留', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', { omitSamples: ['miss', 'great', 'good', 'slideHoldLoop'] });
    const loader = createLoader(fs, 'skin00');
    const recorded = createNative(false);

    const result = await loadKeySoundPack(loader, recorded.native);

    expect(result.loaded).toEqual([]);
    expect(result.errors.length).toBeGreaterThan(0);
    expect(recorded.keyCalls).toContainEqual({ id: KEY_SOUND_SLOT_IDS.tap, path: '' });
  });

  it('切换激活包后重新装载会使用新包路径', async () => {
    const fs = new MemoryFileSystem();
    writePack(fs, 'skin00', { omitSamples: ['miss', 'great', 'good', 'slideHoldLoop'] });
    writePack(fs, 'skin01', {
      omitSamples: ['miss', 'great', 'good', 'slideHoldLoop'],
      samples: { tap: 'tap01.mp3', slide: 'tap01.mp3' },
    });
    fs.addFile('/bundled/keysound/skin01/tap01.mp3');
    const loader = createLoader(fs, 'skin00');
    const first = createNative();
    await loadKeySoundPack(loader, first.native);

    loader.setSelection('keysound', {
      sourceId: 'bundled',
      category: 'keysound',
      id: 'skin01',
    });
    const second = createNative();
    const result = await loadKeySoundPack(loader, second.native);

    expect(result.packId).toBe('skin01');
    expect(second.keyCalls).toContainEqual({
      id: KEY_SOUND_SLOT_IDS.tap,
      path: '/bundled/keysound/skin01/tap01.mp3',
    });
  });
});

describe('toNativeAudioPath', () => {
  it('去掉 file:// 前缀并解码 URL 转义', () => {
    expect(toNativeAudioPath('file:///data/user/0/aao/files/bgm%20001.mp3')).toBe(
      '/data/user/0/aao/files/bgm 001.mp3',
    );
    expect(toNativeAudioPath('/already/plain.mp3')).toBe('/already/plain.mp3');
  });
});
