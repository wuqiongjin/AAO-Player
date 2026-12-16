import { readFileSync } from 'node:fs';
import path from 'node:path';

import {
  PACK_CATEGORIES,
  validatePackManifest,
  type PackCategory,
  type PackManifest,
} from '@/assets/packs';

const FIXTURE_ROOT = path.join(__dirname, '../../src/assets/packs/__fixtures__');

function loadFixture(category: PackCategory): Record<string, unknown> {
  return JSON.parse(readFileSync(path.join(FIXTURE_ROOT, category, 'pack.json'), 'utf8')) as Record<
    string,
    unknown
  >;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function expectInvalid(value: unknown, pathFragment?: string): void {
  const result = validatePackManifest(value);
  expect(result.ok).toBe(false);
  if (!result.ok && pathFragment) {
    expect(result.issues.some((issue) => issue.path.includes(pathFragment))).toBe(true);
  }
}

describe('pack.json v1 校验器', () => {
  it('六类示例 fixture 全部通过，且类别正确', () => {
    for (const category of PACK_CATEGORIES) {
      const result = validatePackManifest(loadFixture(category));
      expect(result.ok).toBe(true);
      if (result.ok) {
        expect(result.manifest.category).toBe(category);
      }
    }
  });

  it('未知字段容忍', () => {
    const fixture = loadFixture('fieldskin');
    fixture.futureField = { addedByUpstream: true };
    const result = validatePackManifest(fixture);
    expect(result.ok).toBe(true);
  });

  it('未知 schemaVersion major 拒绝，1.x minor 容忍', () => {
    const major = loadFixture('bgskin');
    major.schemaVersion = 2;
    expectInvalid(major, 'schemaVersion');

    const minor = loadFixture('bgskin');
    minor.schemaVersion = 1.1;
    expect(validatePackManifest(minor).ok).toBe(true);
  });

  it('缺少公共字段拒绝', () => {
    for (const key of ['schemaVersion', 'category', 'id', 'label']) {
      const fixture = loadFixture('bgskin');
      delete fixture[key];
      expectInvalid(fixture, key === 'schemaVersion' ? 'schemaVersion' : key);
    }
  });

  it('非法 id 与空 label 拒绝', () => {
    const badId = loadFixture('bgskin');
    badId.id = '../escape';
    expectInvalid(badId, 'id');

    const emptyLabel = loadFixture('bgskin');
    emptyLabel.label = '   ';
    expectInvalid(emptyLabel, 'label');
  });

  it('非法相对路径拒绝（绝对路径 / 反斜杠 / .. 越界）', () => {
    for (const badPath of ['/etc/passwd', '..\\escape.png', '../shared/evil.png', 'a//b.png', 'a:b.png']) {
      const fixture = loadFixture('fieldskin');
      fixture.field = badPath;
      expectInvalid(fixture, 'field');
    }
  });

  it('类别与内容错放拒绝', () => {
    const noteSkinWithFiles = loadFixture('note-skin');
    noteSkinWithFiles.files = ['game-ui/x.png'];
    expectInvalid(noteSkinWithFiles, 'files');

    const gameUiWithAtlas = loadFixture('game-ui');
    gameUiWithAtlas.atlas = { file: 'x.png', width: 1, height: 1 };
    expectInvalid(gameUiWithAtlas, 'atlas');

    const noteSkinWithDirectionalSprites = loadFixture('note-skin');
    (noteSkinWithDirectionalSprites.sprites as Record<string, unknown>).dirL = [];
    expectInvalid(noteSkinWithDirectionalSprites, 'sprites.dirL');
  });

  it('game-ui 的 files 必须非空且不得重复', () => {
    const empty = loadFixture('game-ui');
    empty.files = [];
    expectInvalid(empty, 'files');

    const duplicated = loadFixture('game-ui');
    duplicated.files = ['game-ui/a.png', 'game-ui/a.png'];
    expectInvalid(duplicated, 'files[1]');
  });

  it('judge 八格坐标必须完整且落在图集边界内', () => {
    const missing = loadFixture('game-ui');
    delete (missing.judge as Record<string, unknown>).regions;
    (missing.judge as Record<string, unknown>).regions = {
      perfect: { x: 9, y: 185, w: 270, h: 63 },
    };
    expectInvalid(missing, 'judge.regions');

    const outOfBounds = loadFixture('game-ui');
    const judge = outOfBounds.judge as { regions: Record<string, { x: number; y: number; w: number; h: number }> };
    judge.regions.perfect = { x: 500, y: 200, w: 100, h: 100 };
    expectInvalid(outOfBounds, 'judge.regions.perfect');
  });

  it('judge.atlas 与 rankLetters.files 必须列在 files 中', () => {
    const judgeMissing = loadFixture('game-ui');
    judgeMissing.files = (judgeMissing.files as string[]).filter((file) => !file.endsWith('judge.png'));
    expectInvalid(judgeMissing, 'judge.atlas');

    const rankMissing = loadFixture('game-ui');
    rankMissing.files = (rankMissing.files as string[]).filter((file) => !file.endsWith('rank-letter-ss.png'));
    expectInvalid(rankMissing, 'rankLetters.files.ss');
  });

  it('keysound 必需采样缺失拒绝，miss / great / good / stage / slideHoldLoop 可选', () => {
    const missingDirectional = loadFixture('keysound');
    delete ((missingDirectional.samples as Record<string, unknown>).directional as Record<string, unknown>)['3'];
    expectInvalid(missingDirectional, 'samples.directional.3');

    const withStage = loadFixture('keysound');
    const validStage = validatePackManifest(withStage);
    expect(validStage.ok).toBe(true);
    if (validStage.ok && validStage.manifest.category === 'keysound') {
      expect(validStage.manifest.samples.stage).toBe('game_button.mp3');
    }

    const badStage = loadFixture('keysound');
    (badStage.samples as Record<string, unknown>).stage = '../escape.mp3';
    expectInvalid(badStage, 'samples.stage');

    const optional = loadFixture('keysound');
    const samples = optional.samples as Record<string, unknown>;
    delete samples.miss;
    delete samples.great;
    delete samples.good;
    delete samples.stage;
    delete samples.slideHoldLoop;
    expect(validatePackManifest(optional).ok).toBe(true);
  });

  it('返回的 manifest 已规范化（未声明可选字段不出现）', () => {
    const fixture = clone(loadFixture('directional-flick')) as Record<string, unknown>;
    delete fixture.inkL;
    delete fixture.inkR;
    const result = validatePackManifest(fixture);
    expect(result.ok).toBe(true);
    if (result.ok) {
      const manifest = result.manifest as PackManifest;
      expect(manifest.category).toBe('directional-flick');
      expect('inkL' in manifest).toBe(false);
    }
  });
});
