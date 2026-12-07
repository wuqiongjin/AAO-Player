import { Directory, File } from 'expo-file-system';

import type { PackDirectoryEntry, PackFileSystem } from './source';

/**
 * expo-file-system 只接受带 scheme 的 URI，而原生 `ensureBundledPacks()` 返回的是文件系统
 * 绝对路径（如 `/data/user/0/...`）。无 scheme 的路径在这里补成 `file://`，已有 scheme 原样透传。
 */
export function toFileSystemUri(uri: string): string {
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(uri)) {
    return uri;
  }
  const encoded = encodeURI(uri);
  return encoded.startsWith('/') ? `file://${encoded}` : `file:///${encoded}`;
}

/** RN 运行时文件系统适配：包目录由原生 `ensureBundledPacks()` 复制到私有目录后只读访问。 */
export const expoPackFileSystem: PackFileSystem = {
  async readTextFile(uri: string): Promise<string> {
    return new File(toFileSystemUri(uri)).text();
  },
  async exists(uri: string): Promise<boolean> {
    try {
      // expo-file-system 的 File.exists 对目录恒为 false，目录必须用 Directory.exists。
      if (new File(toFileSystemUri(uri)).exists) {
        return true;
      }
      return new Directory(toFileSystemUri(uri)).exists;
    } catch {
      return false;
    }
  },
  async listDirectory(uri: string): Promise<PackDirectoryEntry[]> {
    const directory = new Directory(toFileSystemUri(uri));
    if (!directory.exists) {
      return [];
    }
    return directory.list().map((entry) => ({
      name: entry.name,
      isDirectory: entry instanceof Directory,
    }));
  },
};
