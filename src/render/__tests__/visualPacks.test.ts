import { readFileSync } from 'node:fs';
import path from 'node:path';

import {
  PACK_FILE_NAME,
  PackLoader,
  validatePackManifest,
  type PackCategory,
  type PackFileSystem,
  type PackRecord,
  type PackSelection,
  type PackSource,
} from '@/assets/packs';
import { resolveVisualPackBundle, toNativeFilePath } from '@/render/visualPacks';

const FIXTURES_ROOT = path.join(__dirname, '../../assets/packs/__fixtures__');

const VISUAL_CATEGORIES: PackCategory[] = [
  'note-skin',
  'directional-flick',
  'fieldskin',
  'bgskin',
  'game-ui',
];

/**
 * 用 `__fixtures__/<category>/pack.json` 拼一个只读内存来源。
 *
 * 真实 bundled 目录 `<root>/<category>/<id>/` 是 `scripts/dev/materialize-packs.mjs`
 * 落到 `.local-assets/` 的本地取件产物（gitignore，CI 上不存在），所以这个测试不能依赖它；
 * 目录布局与缺件回退由 `__tests__/packs/packLoader.test.ts` 覆盖。
 */
function createFixtureSource(): {
  source: PackSource;
  selections: Partial<Record<PackCategory, PackSelection>>;
} {
  const sourceId = 'fixtures';
  const records: PackRecord[] = [];
  const selections: Partial<Record<PackCategory, PackSelection>> = {};

  for (const category of VISUAL_CATEGORIES) {
    const raw: unknown = JSON.parse(
      readFileSync(path.join(FIXTURES_ROOT, category, PACK_FILE_NAME), 'utf8'),
    );
    const result = validatePackManifest(raw);
    if (!result.ok) {
      throw new Error(
        `${category} fixture invalid: ${result.issues.map((issue) => issue.path).join(',')}`,
      );
    }
    records.push({
      sourceId,
      sourceKind: 'bundled',
      category,
      id: result.manifest.id,
      label: result.manifest.label,
      rootUri: `/fixtures/${category}/${result.manifest.id}`,
      manifest: result.manifest,
    });
    selections[category] = { sourceId, category, id: result.manifest.id };
  }

  const source: PackSource = {
    id: sourceId,
    kind: 'bundled',
    label: 'Fixture packs',
    isAvailable: async () => true,
    listPacks: async (category) =>
      records.filter((record) => !category || record.category === category),
    getPack: async (category, id) =>
      records.find((record) => record.category === category && record.id === id) ?? null,
  };

  return { source, selections };
}

/** 存在性一律为真：这里只验证 pack.json 声明 → 桥接字段的映射，不验证真实文件落盘。 */
const presentFileSystem: PackFileSystem = {
  exists: async () => true,
  readTextFile: async (uri) => {
    throw new Error(`unexpected readTextFile: ${uri}`);
  },
  listDirectory: async () => [],
};

describe('resolveVisualPackBundle', () => {
  it('decodes file:// URIs to clean native filesystem paths', () => {
    expect(toNativeFilePath('file:///data/user/0/app/aao%20packs/skin00/a.png')).toBe(
      '/data/user/0/app/aao packs/skin00/a.png',
    );
    expect(toNativeFilePath('/var/mobile/packs/skin00/a.png')).toBe('/var/mobile/packs/skin00/a.png');
  });

  it('resolves all 5 visual pack categories and 8 judge regions from PackLoader', async () => {
    const { source, selections } = createFixtureSource();
    const loader = new PackLoader({ sources: [source], fs: presentFileSystem, selections });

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
