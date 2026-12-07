/**
 * 拼接包内路径。只做字符串层面的 `/` 拼接，不依赖 Node `path`，可直接在 RN 运行时使用。
 * 传入的相对路径必须先通过 `isSafePackRelativePath` 校验。
 */
export function joinPackPath(...parts: string[]): string {
  const cleaned = parts
    .map((part, index) => {
      let value = part.trim();
      if (index > 0) {
        value = value.replace(/^\/+/, '');
      }
      if (index < parts.length - 1) {
        value = value.replace(/\/+$/, '');
      }
      return value;
    })
    .filter((part) => part.length > 0);
  return cleaned.join('/');
}
