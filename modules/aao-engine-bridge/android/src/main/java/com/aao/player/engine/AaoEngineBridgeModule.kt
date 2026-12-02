package com.aao.player.engine

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class AaoEngineBridgeModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("AaoEngineBridge")

    Function("getEngineVersion") {
      AaoEngineNative.nativeGetVersion()
    }
  }
}
