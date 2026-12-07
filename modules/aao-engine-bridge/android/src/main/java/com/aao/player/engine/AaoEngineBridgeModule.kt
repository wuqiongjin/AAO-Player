package com.aao.player.engine

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class AaoEngineBridgeModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("AaoEngineBridge")

    Function("getEngineVersion") {
      AaoEngineNative.nativeGetVersion()
    }

    Function("audioStart") {
      AaoEngineNative.nativeAudioStart() == 0
    }

    Function("audioStop") {
      AaoEngineNative.nativeAudioStop()
    }

    Function("audioTriggerKeySound") { id: Int, gain: Double ->
      AaoEngineNative.nativeAudioTriggerKeySound(id, gain.toFloat()) == 0
    }

    Function("audioSetSlideHoldLoop") { active: Boolean ->
      AaoEngineNative.nativeAudioSetSlideHoldLoop(active)
    }

    Function("audioSetMetronome") { enabled: Boolean, bpm: Double, beatsPerBar: Int ->
      AaoEngineNative.nativeAudioSetMetronome(enabled, bpm, beatsPerBar)
    }

    Function("audioSetKeySoundEnabled") { enabled: Boolean ->
      AaoEngineNative.nativeAudioSetKeySoundEnabled(enabled)
    }

    Function("audioSetUserOffsetMs") { offsetMs: Double ->
      AaoEngineNative.nativeAudioSetUserOffsetMs(offsetMs)
    }

    Function("audioGetStatusJson") {
      AaoEngineNative.nativeAudioGetStatusJson()
    }

    AsyncFunction("ensureBundledPacks") {
      val context = appContext.reactContext?.applicationContext ?: return@AsyncFunction ""
      AaoBundledPacks.ensure(context)
    }
  }
}
