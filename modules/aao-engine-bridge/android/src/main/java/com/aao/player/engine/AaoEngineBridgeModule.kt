package com.aao.player.engine

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class AaoEngineBridgeModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("AaoEngineBridge")

    OnDestroy {
      AaoEngineNative.nativeRenderSessionStop()
      AaoEngineNative.nativeAudioStop()
    }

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

    AsyncFunction("audioLoadKeySound") { id: Int, path: String ->
      AaoEngineNative.nativeAudioLoadKeySound(id, path) == 0
    }

    AsyncFunction("audioLoadSlideHoldLoop") { path: String ->
      AaoEngineNative.nativeAudioLoadSlideHoldLoop(path) == 0
    }

    AsyncFunction("audioLoadBgm") { path: String ->
      AaoEngineNative.nativeAudioLoadBgm(path)
    }

    Function("audioPlay") {
      AaoEngineNative.nativeAudioPlay()
    }

    Function("audioPause") {
      AaoEngineNative.nativeAudioPause()
    }

    Function("audioSeek") { songTimeSec: Double, bgmGateSec: Double ->
      AaoEngineNative.nativeAudioSeek(songTimeSec, bgmGateSec)
    }

    Function("audioSetRate") { rate: Double ->
      AaoEngineNative.nativeAudioSetRate(rate)
    }

    Function("audioSetBgmVolume") { volume: Double ->
      AaoEngineNative.nativeAudioSetBgmVolume(volume.toFloat())
    }

    Function("audioSetSeVolume") { volume: Double ->
      AaoEngineNative.nativeAudioSetSeVolume(volume.toFloat())
    }

    Function("audioUnloadBgm") {
      AaoEngineNative.nativeAudioUnloadBgm()
    }

    Function("audioGetStatusJson") {
      AaoEngineNative.nativeAudioGetStatusJson()
    }

    AsyncFunction("ensureBundledPacks") {
      val context = appContext.reactContext?.applicationContext ?: return@AsyncFunction ""
      AaoBundledPacks.ensure(context)
    }

    /* ---- Ticket 04: 120Hz wgpu gameplay renderer ---- */

    Function("renderSessionStart") {
      AaoEngineNative.nativeRenderSessionStart() == 0
    }

    Function("renderSessionStop") {
      AaoEngineNative.nativeRenderSessionStop()
    }

    AsyncFunction("renderLoadPacksJson") { packsJson: String ->
      AaoEngineNative.nativeRenderLoadPacksJson(packsJson) == 0
    }

    AsyncFunction("renderLoadChartFile") { chartPath: String, ruleProfile: Int ->
      AaoEngineNative.nativeRenderLoadChartFile(chartPath, ruleProfile) == 0
    }

    Function("renderClearChart") {
      AaoEngineNative.nativeRenderClearChart()
    }

    Function("renderUpdateConfigJson") { configJson: String ->
      AaoEngineNative.nativeRenderUpdateConfigJson(configJson) == 0
    }

    View(AaoGameplayView::class) {
      Events("onLifecycleEvent")
    }
  }
}
