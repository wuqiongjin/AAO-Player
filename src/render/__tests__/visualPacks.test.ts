import fs from 'node:fs/promises';
import path from 'node:path';

import {
  BundledPackSource,
  PackLoader,
  createBundledSelections,
  type PackFileSystem,
} from '@/assets/packs';
import { resolveVisualPackBundle, toNativeFilePath } from '@/render/visualPacks';

const nodeFs: PackFileSystem = {
  async exists(uri) {
    try {
      await fs.access(uri);
      return true;
    } catch {
      return false;
    }
  },
  async listDirectory(uri) {
    const entries = await fs.readdir(uri, { withFileTypes: true });
    return entries.map((e) => ({ name: e.name, isDirectory: e.isDirectory() }));
  },
  async readTextFile(uri) {
    return fs.readFile(uri, 'utf8');
  },
};

describe('resolveVisualPackBundle', () => {
  it('decodes file:// URIs to clean native filesystem paths', () => {
    expect(toNativeFilePath('file:///data/user/0/app/aao%20packs/skin00/a.png')).toBe(
      '/data/user/0/app/aao packs/skin00/a.png',
    );
    expect(toNativeFilePath('/var/mobile/packs/skin00/a.png')).toBe('/var/mobile/packs/skin00/a.png');
  });

  it('resolves all 5 visual pack categories and 8 judge regions from PackLoader', async () => {
    const bundledRoot = path.resolve(process.cwd(), '.local-assets/packs/bundled/aao-packs');
    const fixturesRoot = path.resolve(process.cwd(), 'src/assets/packs/__fixtures__');
    let root = fixturesRoot;
    try {
      if ((await fs.stat(bundledRoot)).isDirectory()) {
        root = bundledRoot;
      }
    } catch {
      // fallback to fixtures in environments without fetched assets
    }

    const source = new BundledPackSource({ rootUri: root, fs: nodeFs });
    const selections = createBundledSelections('bundled');
    const loader = new PackLoader({
      sources: [source],
      fs: nodeFs,
      selections,
      defaultPacks: selections,
    });

    const bundle = await resolveVisualPackBundle(loader);
    expect(bundle.noteSkin.atlasPath).toBeTruthy();
    expect(bundle.noteSkin.sprites.tap.length).toBe(7);
    expect(bundle.noteSkin.bandPath).toBeTruthy();
    expect(bundle.directionalFlick.atlasPath).toBeTruthy();
    expect(bundle.directionalFlick.sprites.dirL.length).toBe(7);
    expect(bundle.directionalFlick.dirLInk.length).toBe(7);
    expect(bundle.fieldSkin.fieldPath).toBeTruthy();
    expect(bundle.fieldSkin.playLinePath).toBeTruthy();
    expect(bundle.bgSkin.backgroundPath).toBeTruthy();
    expect(bundle.gameUi.judge.atlasPath).toBeTruthy();
    expect(Object.keys(bundle.gameUi.judge.regions)).toEqual(
      expect.arrayContaining(['perfect', 'great', 'good', 'bad', 'miss', 'slow', 'fast', 'auto']),
    );
  });
});
