package com.aao.player.engine

internal object AaoEngineNative {
  init {
    System.loadLibrary("aao_engine")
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
}
