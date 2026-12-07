package com.aao.player.engine

import android.content.Context
import java.io.File
import java.io.IOException

/**
 * 把构建期嵌入的 `aao-packs/` 递归复制到应用私有目录 `packs/bundled/`（票 13）。
 *
 * - 源码目录来自 assets 根（Gradle 构建期从 `.local-assets/packs/bundled/aao-packs` 复制）；
 * - 首次启动（或 `_bundle-version.txt` 变化）才复制；
 * - 先写 staging 目录，再 rename 原子替换，避免半成品目录被 loader 读到；
 * - 未嵌入素材时返回空串，不报错。
 */
internal object AaoBundledPacks {
  private const val ASSET_ROOT = "aao-packs"
  private const val VERSION_FILE = "_bundle-version.txt"
  private const val TARGET_RELATIVE = "packs/bundled"
  private const val MARKER = ".bundle-version"

  @Synchronized
  fun ensure(context: Context): String {
    val version = readAssetText(context, "$ASSET_ROOT/$VERSION_FILE")?.trim().orEmpty()
    if (version.isEmpty()) {
      return ""
    }

    val target = File(context.filesDir, TARGET_RELATIVE)
    val marker = File(target, MARKER)
    val markerVersion = if (target.isDirectory && marker.isFile) {
      runCatching { marker.readText().trim() }.getOrDefault("")
    } else {
      ""
    }
    if (markerVersion == version) {
      return target.absolutePath
    }

    val staging = File(context.filesDir, "packs/.bundled-staging-${System.nanoTime()}")
    val backup = File(context.filesDir, "packs/.bundled-backup-${System.nanoTime()}")
    try {
      staging.mkdirs()
      copyAssetNode(context, ASSET_ROOT, staging)

      if (target.exists() && !target.renameTo(backup)) {
        throw IOException("无法备份旧资源包目录：${target.absolutePath}")
      }
      if (!staging.renameTo(target)) {
        if (backup.exists()) {
          backup.renameTo(target)
        }
        throw IOException("无法替换资源包目录：${target.absolutePath}")
      }

      runCatching { File(target, MARKER).writeText(version) }
      backup.deleteRecursively()
      return target.absolutePath
    } catch (error: IOException) {
      android.util.Log.w("AaoBundledPacks", "内置资源包复制失败", error)
      return ""
    } finally {
      staging.deleteRecursively()
      if (!target.exists() && backup.exists()) {
        backup.renameTo(target)
      }
    }
  }

  private fun readAssetText(context: Context, assetPath: String): String? {
    return try {
      context.assets.open(assetPath).bufferedReader().use { it.readText() }
    } catch (_: IOException) {
      null
    }
  }

  private fun copyAssetNode(context: Context, assetPath: String, destination: File) {
    val children = context.assets.list(assetPath)
    if (children != null && children.isNotEmpty()) {
      destination.mkdirs()
      for (child in children) {
        copyAssetNode(context, "$assetPath/$child", File(destination, child))
      }
      return
    }

    // list() 为空：可能是文件，也可能是空目录。优先按文件复制，失败则建目录。
    try {
      context.assets.open(assetPath).use { input ->
        destination.parentFile?.mkdirs()
        destination.outputStream().use { output -> input.copyTo(output) }
      }
    } catch (_: IOException) {
      destination.mkdirs()
    }
  }
}
