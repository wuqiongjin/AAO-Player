import { toFileSystemUri } from '@/assets/packs';

/**
 * 回归：原生 `ensureBundledPacks()` 返回的是文件系统绝对路径，而 expo-file-system
 * 只接受带 scheme 的 URI（Android `java.io.File(URI)` 对无 scheme 路径直接抛
 * "URI is not absolute"），键音包因此全部回落 placeholder、真机无声。
 */
describe('toFileSystemUri', () => {
  it('给 Android 私有目录绝对路径补 file:// scheme', () => {
    expect(toFileSystemUri('/data/user/0/com.aao.player/files/packs/bundled')).toBe(
      'file:///data/user/0/com.aao.player/files/packs/bundled',
    );
  });

  it('编码 iOS Application Support 路径中的空格', () => {
    expect(
      toFileSystemUri('/var/mobile/Containers/Data/Application/ABC/Library/Application Support/packs/bundled'),
    ).toBe(
      'file:///var/mobile/Containers/Data/Application/ABC/Library/Application%20Support/packs/bundled',
    );
  });

  it('已有 scheme 的 URI 原样透传', () => {
    expect(toFileSystemUri('file:///data/user/0/com.aao.player/files/packs/bundled')).toBe(
      'file:///data/user/0/com.aao.player/files/packs/bundled',
    );
    expect(toFileSystemUri('content://media/external/audio/1')).toBe(
      'content://media/external/audio/1',
    );
  });
});
