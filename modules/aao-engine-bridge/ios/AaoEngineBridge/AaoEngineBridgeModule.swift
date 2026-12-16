import AaoEngine
import AVFoundation
import ExpoModulesCore

public class AaoEngineBridgeModule: Module {
  private var interruptionObserver: NSObjectProtocol?
  private var routeChangeObserver: NSObjectProtocol?
  private var isInterrupted = false

  public func definition() -> ModuleDefinition {
    Name("AaoEngineBridge")

    OnCreate {
      AaoEdgeDeferral.install()
    }

    OnDestroy {
      _ = aao_render_session_stop()
      self.teardownAudioSessionObservers()
      _ = aao_audio_stop()
    }

    Function("getEngineVersion") { () -> String in
      guard let cStr = aao_engine_version() else {
        return "aao-engine unknown"
      }
      return String(cString: cStr)
    }

    Function("audioStart") { () -> Bool in
      self.isInterrupted = false
      self.configureAudioSession()
      self.installAudioSessionObservers()
      let ok = aao_audio_start() == 0
      if ok {
        let session = AVAudioSession.sharedInstance()
        aao_audio_ios_session_updated(
          UInt32(max(session.sampleRate.rounded(), 8000)),
          session.ioBufferDuration,
          session.outputLatency
        )
      }
      return ok
    }

    Function("audioStop") { () -> Void in
      self.isInterrupted = false
      _ = aao_audio_stop()
      self.teardownAudioSessionObservers()
    }

    Function("audioTriggerKeySound") { (id: Int, gain: Double) -> Bool in
      guard id >= 0 && id <= Int(UInt8.max) else {
        return false
      }
      return aao_audio_trigger_key_sound(UInt8(id), Float(gain)) == 0
    }

    Function("audioSetSlideHoldLoop") { (active: Bool) -> Void in
      _ = aao_audio_set_slide_hold_loop(active)
    }

    Function("audioSetMetronome") { (enabled: Bool, bpm: Double, beatsPerBar: Int) -> Void in
      let beats = UInt8(max(1, min(16, beatsPerBar)))
      _ = aao_audio_set_metronome(enabled, bpm, beats)
    }

    Function("audioSetKeySoundEnabled") { (enabled: Bool) -> Void in
      _ = aao_audio_set_key_sound_enabled(enabled)
    }

    Function("audioSetUserOffsetMs") { (offsetMs: Double) -> Void in
      _ = aao_audio_set_user_offset_ms(offsetMs)
    }

    // Real key-sound/BGM loading runs on Expo's module queue (AsyncFunction) and decodes
    // straight from local filesystem paths; audio bytes never cross the JS bridge.
    AsyncFunction("audioLoadKeySound") { (id: Int, path: String) -> Bool in
      guard id >= 0 && id <= Int(UInt8.max) else {
        return false
      }
      return path.withCString { aao_audio_load_key_sound(UInt8(id), $0) == 0 }
    }

    AsyncFunction("audioLoadSlideHoldLoop") { (path: String) -> Bool in
      path.withCString { aao_audio_load_slide_hold_loop($0) == 0 }
    }

    AsyncFunction("audioLoadBgm") { (path: String) -> Double in
      path.withCString { aao_audio_load_bgm($0) }
    }

    Function("audioPlay") { () -> Void in
      _ = aao_audio_play()
    }

    Function("audioPause") { () -> Void in
      _ = aao_audio_pause()
    }

    Function("audioSeek") { (songTimeSec: Double, bgmGateSec: Double) -> Void in
      _ = aao_audio_seek(songTimeSec, bgmGateSec)
    }

    Function("audioSetRate") { (rate: Double) -> Void in
      _ = aao_audio_set_rate(rate)
    }

    Function("audioSetBgmVolume") { (volume: Double) -> Void in
      _ = aao_audio_set_bgm_volume(Float(volume))
    }

    Function("audioSetSeVolume") { (volume: Double) -> Void in
      _ = aao_audio_set_se_volume(Float(volume))
    }

    Function("audioUnloadBgm") { () -> Void in
      _ = aao_audio_unload_bgm()
    }

    Function("audioGetStatusJson") { () -> String in
      guard let raw = aao_audio_status_json() else {
        return "{}"
      }
      defer { aao_string_free(raw) }
      return String(cString: raw)
    }


    AsyncFunction("ensureBundledPacks") { () -> String in
      AaoBundledPacks.ensure()
    }

    /* ---- Ticket 04: 120Hz wgpu gameplay renderer ---- */

    Function("renderSessionStart") { () -> Bool in
      aao_render_session_start(aaoLifecycleCBridge, nil) == 0
    }

    Function("renderSessionStop") { () -> Void in
      _ = aao_render_session_stop()
    }

    AsyncFunction("renderLoadPacksJson") { (packsJson: String) -> Bool in
      packsJson.withCString { aao_render_load_packs_json($0) == 0 }
    }

    AsyncFunction("renderLoadChartFile") { (chartPath: String, ruleProfile: Int) -> Bool in
      let profile = UInt8(max(0, min(1, ruleProfile)))
      return chartPath.withCString { aao_render_load_chart_file($0, profile) == 0 }
    }

    Function("renderClearChart") { () -> Void in
      _ = aao_render_clear_chart()
    }

    Function("renderUpdateConfigJson") { (configJson: String) -> Bool in
      configJson.withCString { aao_render_update_config_json($0) == 0 }
    }

    View(AaoGameplayView.self) {
      Events("onLifecycleEvent")
    }
  }

  private func configureAudioSession() {
    let session = AVAudioSession.sharedInstance()
    do {
      try session.setCategory(.playback, mode: .default, options: [])
      // Request ~5ms I/O buffer duration for low-latency rhythm-game playback.
      try session.setPreferredIOBufferDuration(0.005)
      try session.setActive(true)
    } catch {
      // Best-effort session setup; CoreAudio RemoteIO still attempts to open.
    }
  }

  private func installAudioSessionObservers() {
    if interruptionObserver == nil {
      interruptionObserver = NotificationCenter.default.addObserver(
        forName: AVAudioSession.interruptionNotification,
        object: AVAudioSession.sharedInstance(),
        queue: nil
      ) { [weak self] notification in
        guard
          let userInfo = notification.userInfo,
          let typeValue = userInfo[AVAudioSessionInterruptionTypeKey] as? UInt,
          let type = AVAudioSession.InterruptionType(rawValue: typeValue)
        else {
          return
        }
        switch type {
        case .began:
          self?.isInterrupted = true
          _ = aao_audio_pause()
          aao_audio_ios_interruption(true, false)
          DispatchQueue.main.async {
            AaoLifecycleRouter.shared.activeView?.pauseForFocusLoss(reason: "audio_interruption")
          }
        case .ended:
          self?.isInterrupted = false
          let optionsValue = userInfo[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
          let options = AVAudioSession.InterruptionOptions(rawValue: optionsValue)
          let shouldResume = options.contains(.shouldResume)
          if shouldResume {
            self?.configureAudioSession()
          }
          aao_audio_ios_interruption(false, shouldResume)
        @unknown default:
          break
        }
      }
    }

    if routeChangeObserver == nil {
      routeChangeObserver = NotificationCenter.default.addObserver(
        forName: AVAudioSession.routeChangeNotification,
        object: AVAudioSession.sharedInstance(),
        queue: nil
      ) { [weak self] notification in
        guard self?.isInterrupted != true else {
          return
        }
        if
          let userInfo = notification.userInfo,
          let reasonValue = userInfo[AVAudioSessionRouteChangeReasonKey] as? UInt,
          let reason = AVAudioSession.RouteChangeReason(rawValue: reasonValue)
        {
          switch reason {
          case .newDeviceAvailable, .oldDeviceUnavailable, .override, .routeConfigurationChange,
               .wakeFromSleep:
            break
          default:
            return
          }
        }
        let session = AVAudioSession.sharedInstance()
        aao_audio_ios_route_change(
          UInt32(max(session.sampleRate.rounded(), 8000)),
          session.ioBufferDuration,
          session.outputLatency
        )
      }
    }
  }

  private func teardownAudioSessionObservers() {
    if let obs = interruptionObserver {
      NotificationCenter.default.removeObserver(obs)
      interruptionObserver = nil
    }
    if let obs = routeChangeObserver {
      NotificationCenter.default.removeObserver(obs)
      routeChangeObserver = nil
    }
  }
}
