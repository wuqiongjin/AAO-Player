import Foundation

/**
 * 把构建期嵌入的 `aao-packs/` 递归复制到 Application Support 下的 `packs/bundled/`（票 13）。
 *
 * - 源码目录来自 app bundle 资源根（Xcode run script 构建期复制）；
 * - 首次启动（或 `_bundle-version.txt` 变化）才复制；
 * - 先写 staging 目录，再 move 原子替换，避免半成品目录被 loader 读到；
 * - 未嵌入素材时返回空串，不报错。
 */
enum AaoBundledPacks {
  private static let assetRoot = "aao-packs"
  private static let versionFile = "_bundle-version.txt"
  private static let markerName = ".bundle-version"

  static func ensure() -> String {
    let fileManager = FileManager.default
    guard
      let sourceRoot = Bundle.main.resourceURL?.appendingPathComponent(assetRoot, isDirectory: true),
      let version = try? String(
        contentsOf: sourceRoot.appendingPathComponent(versionFile),
        encoding: .utf8
      ).trimmingCharacters(in: .whitespacesAndNewlines),
      !version.isEmpty
    else {
      return ""
    }

    guard
      let support = fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    else {
      return ""
    }
    let packsRoot = support.appendingPathComponent("packs", isDirectory: true)
    let target = packsRoot.appendingPathComponent("bundled", isDirectory: true)
    let marker = target.appendingPathComponent(markerName)

    if
      let existing = try? String(contentsOf: marker, encoding: .utf8)
        .trimmingCharacters(in: .whitespacesAndNewlines),
      existing == version
    {
      return target.path
    }

    let staging = packsRoot.appendingPathComponent(
      ".bundled-staging-\(UUID().uuidString)",
      isDirectory: true
    )
    let backup = packsRoot.appendingPathComponent(
      ".bundled-backup-\(UUID().uuidString)",
      isDirectory: true
    )

    do {
      try fileManager.createDirectory(at: packsRoot, withIntermediateDirectories: true)
      try fileManager.copyItem(at: sourceRoot, to: staging)

      if fileManager.fileExists(atPath: target.path) {
        try fileManager.moveItem(at: target, to: backup)
      }
      do {
        try fileManager.moveItem(at: staging, to: target)
      } catch {
        if fileManager.fileExists(atPath: backup.path) {
          try? fileManager.moveItem(at: backup, to: target)
        }
        throw error
      }

      try? version.write(
        to: target.appendingPathComponent(markerName),
        atomically: true,
        encoding: .utf8
      )
      try? fileManager.removeItem(at: backup)
      return target.path
    } catch {
      try? fileManager.removeItem(at: staging)
      if !fileManager.fileExists(atPath: target.path), fileManager.fileExists(atPath: backup.path) {
        try? fileManager.moveItem(at: backup, to: target)
      }
      return ""
    }
  }
}
