package com.aao.player.engine

import android.os.Handler
import android.os.Looper
import android.view.Surface
import java.util.concurrent.atomic.AtomicReference

internal object AaoEngineNative {
  init {
    System.loadLibrary("aao_engine")
  }

  private val mainHandler = Handler(Looper.getMainLooper())
  private val lifecycleListener = AtomicReference<((Int, String) -> Unit)?>(null)

  fun setLifecycleListener(listener: ((Int, String) -> Unit)?) {
    lifecycleListener.set(listener)
  }

  /** Invoked from Rust gameplay thread via JNI on discrete lifecycle events (never per-frame). */
  @JvmStatic
  fun onNativeLifecycleEvent(code: Int, detail: String) {
    val cb = lifecycleListener.get() ?: return
    mainHandler.post { cb(code, detail) }
  }

  @JvmStatic
  external fun nativeGetVersion(): String

  @JvmStatic
  external fun nativeAudioStart(): Int

  @JvmStatic
  external fun nativeAudioStop(): Int

  @JvmStatic
  external fun nativeAudioTriggerKeySound(id: Int, gain: Float): Int

  @JvmStatic
  external fun nativeAudioSetSlideHoldLoop(active: Boolean): Int

  @JvmStatic
  external fun nativeAudioSetMetronome(enabled: Boolean, bpm: Double, beatsPerBar: Int): Int

  @JvmStatic
  external fun nativeAudioSetKeySoundEnabled(enabled: Boolean): Int

  @JvmStatic
  external fun nativeAudioSetUserOffsetMs(offsetMs: Double): Int

  @JvmStatic
  external fun nativeAudioLoadKeySound(id: Int, path: String): Int

  @JvmStatic
  external fun nativeAudioLoadSlideHoldLoop(path: String): Int

  @JvmStatic
  external fun nativeAudioLoadBgm(path: String): Double

  @JvmStatic
  external fun nativeAudioPlay(): Int

  @JvmStatic
  external fun nativeAudioPause(): Int

  @JvmStatic
  external fun nativeAudioSeek(songTimeSec: Double, bgmGateSec: Double): Int

  @JvmStatic
  external fun nativeAudioSetRate(rate: Double): Int

  @JvmStatic
  external fun nativeAudioSetBgmVolume(volume: Float): Int

  @JvmStatic
  external fun nativeAudioSetSeVolume(volume: Float): Int

  @JvmStatic
  external fun nativeAudioUnloadBgm(): Int

  @JvmStatic
  external fun nativeAudioGetStatusJson(): String

  /* ---- Ticket 04: 120Hz wgpu gameplay renderer & multi-touch ---- */

  @JvmStatic
  external fun nativeRenderSessionStart(): Int

  @JvmStatic
  external fun nativeRenderSessionStop(): Int

  @JvmStatic
  external fun nativeRenderAttachSurface(surface: Surface, width: Int, height: Int): Int

  @JvmStatic
  external fun nativeRenderResizeSurface(width: Int, height: Int): Int

  @JvmStatic
  external fun nativeRenderDetachSurface(): Int

  @JvmStatic
  external fun nativeRenderLoadPacksJson(packsJson: String): Int

  @JvmStatic
  external fun nativeRenderLoadChartFile(chartPath: String, ruleProfile: Int): Int

  @JvmStatic
  external fun nativeRenderClearChart(): Int

  @JvmStatic
  external fun nativeRenderUpdateConfigJson(configJson: String): Int

  @JvmStatic
  external fun nativeRenderSetSafeInsets(left: Float, top: Float, right: Float, bottom: Float): Int

  @JvmStatic
  external fun nativeRenderNotifyVsync()

  @JvmStatic
  external fun nativeRenderPushTouch(
    pointerId: Int,
    phase: Int,
    xPx: Float,
    yPx: Float,
    hostTimeNs: Long,
    isHistorical: Boolean,
  ): Boolean
}
