package com.aao.player.engine

internal object AaoEngineNative {
  init {
    System.loadLibrary("aao_engine")
  }

  @JvmStatic
  external fun nativeGetVersion(): String
}
