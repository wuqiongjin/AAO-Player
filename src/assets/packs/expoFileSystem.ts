import { Directory, File } from 'expo-file-system';

import type { PackDirectoryEntry, PackFileSystem } from './source';

/** RN 运行时文件系统适配：包目录由原生 `ensureBundledPacks()` 复制到私有目录后只读访问。 */
export const expoPackFileSystem: PackFileSystem = {
  async readTextFile(uri: string): Promise<string> {
    return new File(uri).text();
  },
  async exists(uri: string): Promise<boolean> {
    try {
      // expo-file-system 的 File.exists 对目录恒为 false，目录必须用 Directory.exists。
      if (new File(uri).exists) {
        return true;
      }
      return new Directory(uri).exists;
    } catch {
      return false;
    }
  },
  async listDirectory(uri: string): Promise<PackDirectoryEntry[]> {
    const directory = new Directory(uri);
    if (!directory.exists) {
      return [];
    }
    return directory.list().map((entry) => ({
      name: entry.name,
      isDirectory: entry instanceof Directory,
    }));
  },
};
