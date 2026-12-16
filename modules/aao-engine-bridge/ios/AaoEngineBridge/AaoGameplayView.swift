import AaoEngine
import ExpoModulesCore
import Metal
import QuartzCore
import UIKit

/// Weakly-held active view reference for discrete C-callback lifecycle event delivery (never per-frame).
internal final class AaoLifecycleRouter {
  static let shared = AaoLifecycleRouter()
  weak var activeView: AaoGameplayView?

  func dispatch(code: UInt8, detail: String) {
    let type: String
    switch code {
    case 0: type = "ready"
    case 1: type = "paused"
    case 2: type = "finished"
    case 3: type = "failed"
    case 5: type = "pauseRequested"
    default: type = "error"
    }
    DispatchQueue.main.async { [weak self] in
      self?.activeView?.onLifecycleEvent([
        "type": type,
        "detail": detail,
      ])
    }
  }
}

internal let aaoLifecycleCBridge: AaoLifecycleCallback = { code, detailPtr, _ in
  let detail = detailPtr.map { String(cString: $0) } ?? ""
  AaoLifecycleRouter.shared.dispatch(code: code, detail: detail)
}

/// UIView backed directly by `CAMetalLayer` (avoids MTKView internal drawable conflicts with wgpu).
private final class MetalSurfaceHostView: UIView {
  override class var layerClass: AnyClass {
    return CAMetalLayer.self
  }

  var metalLayer: CAMetalLayer {
    return layer as! CAMetalLayer
  }

  private var activePointerIds: [ObjectIdentifier: UInt32] = [:]
  private var nextPointerId: UInt32 = 1

  override init(frame: CGRect) {
    super.init(frame: frame)
    isMultipleTouchEnabled = true
    isOpaque = true
    backgroundColor = .black
    metalLayer.isOpaque = true
    metalLayer.framebufferOnly = true
    metalLayer.pixelFormat = .bgra8Unorm
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  private func pointerId(for touch: UITouch) -> UInt32 {
    let key = ObjectIdentifier(touch)
    if let existing = activePointerIds[key] {
      return existing
    }
    let assigned = nextPointerId
    nextPointerId = nextPointerId &+ 1
    if nextPointerId == 0 { nextPointerId = 1 }
    activePointerIds[key] = assigned
    return assigned
  }

  private static let phaseDown: UInt8 = 0
  private static let phaseMove: UInt8 = 1
  private static let phaseUp: UInt8 = 2
  private static let phaseCancel: UInt8 = 3

  private func push(sample: UITouch, pointerId pid: UInt32, phase: UInt8, isHistorical: Bool) {
    let scale = max(contentScaleFactor, 1.0)
    let pt = sample.location(in: self)
    let xPx = Float(pt.x * scale)
    let yPx = Float(pt.y * scale)
    // UITouch.timestamp shares ProcessInfo.systemUptime / mach_absolute_time monotonic clock base.
    let tsNs = UInt64(max(0.0, sample.timestamp) * 1_000_000_000.0)
    _ = aao_render_push_touch(pid, phase, xPx, yPx, tsNs, isHistorical)
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches {
      push(sample: touch, pointerId: pointerId(for: touch), phase: Self.phaseDown, isHistorical: false)
    }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches {
      // Reuse the parent UITouch's stable pointerId for all coalesced samples (transient copies have distinct ObjectIdentifiers).
      let pid = pointerId(for: touch)
      if let coalesced = event?.coalescedTouches(for: touch), !coalesced.isEmpty {
        let lastIndex = coalesced.count - 1
        for (idx, sample) in coalesced.enumerated() {
          push(sample: sample, pointerId: pid, phase: Self.phaseMove, isHistorical: idx < lastIndex)
        }
      } else {
        push(sample: touch, pointerId: pid, phase: Self.phaseMove, isHistorical: false)
      }
    }
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches {
      let pid = pointerId(for: touch)
      push(sample: touch, pointerId: pid, phase: Self.phaseUp, isHistorical: false)
      activePointerIds.removeValue(forKey: ObjectIdentifier(touch))
    }
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches {
      let pid = pointerId(for: touch)
      push(sample: touch, pointerId: pid, phase: Self.phaseCancel, isHistorical: false)
      activePointerIds.removeValue(forKey: ObjectIdentifier(touch))
    }
  }

  func resetPointers() {
    activePointerIds.removeAll(keepingCapacity: true)
  }
}

/// Full-screen iOS `CAMetalLayer` gameplay view with 120Hz `CADisplayLink` VSync signaler
/// and synchronous surface attach/resize/detach handshakes.
public final class AaoGameplayView: ExpoView {
  let onLifecycleEvent = EventDispatcher()

  private let hostView = MetalSurfaceHostView(frame: .zero)
  private var displayLink: CADisplayLink?
  private var surfaceAttached = false
  private var lastDrawableWidth: UInt32 = 0
  private var lastDrawableHeight: UInt32 = 0
  private var backgroundObserver: NSObjectProtocol?
  private var foregroundObserver: NSObjectProtocol?

  public required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    clipsToBounds = true
    isMultipleTouchEnabled = true
    backgroundColor = .black
    hostView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    addSubview(hostView)
    installAppLifecycleObservers()
  }

  deinit {
    teardownObservers()
    detachSurfaceSync()
  }

  public override func willMove(toWindow newWindow: UIWindow?) {
    if newWindow == nil {
      // Synchronous handshake before layer/window disappears.
      detachSurfaceSync()
      if AaoLifecycleRouter.shared.activeView === self {
        AaoLifecycleRouter.shared.activeView = nil
      }
      UIApplication.shared.isIdleTimerDisabled = false
    }
    super.willMove(toWindow: newWindow)
  }

  public override func didMoveToWindow() {
    super.didMoveToWindow()
    if window != nil {
      AaoEdgeDeferral.install()
      AaoLifecycleRouter.shared.activeView = self
      UIApplication.shared.isIdleTimerDisabled = true
      updateScaleAndSurface()
    }
  }

  public override func layoutSubviews() {
    super.layoutSubviews()
    hostView.frame = bounds
    if window != nil {
      updateScaleAndSurface()
      pushSafeInsets()
    }
  }

  public override func safeAreaInsetsDidChange() {
    super.safeAreaInsetsDidChange()
    if window != nil {
      pushSafeInsets()
    }
  }

  private func currentScale() -> CGFloat {
    return window?.screen.nativeScale ?? UIScreen.main.nativeScale
  }

  private func pushSafeInsets() {
    let scale = Float(max(currentScale(), 1.0))
    let insets = safeAreaInsets
    _ = aao_render_set_safe_insets(
      Float(insets.left) * scale,
      Float(insets.top) * scale,
      Float(insets.right) * scale,
      Float(insets.bottom) * scale
    )
  }

  private func updateScaleAndSurface() {
    let scale = max(currentScale(), 1.0)
    hostView.contentScaleFactor = scale
    hostView.metalLayer.contentsScale = scale

    let widthPx = UInt32(max(1.0, (bounds.width * scale).rounded()))
    let heightPx = UInt32(max(1.0, (bounds.height * scale).rounded()))
    if bounds.width < 1.0 || bounds.height < 1.0 {
      return
    }

    if surfaceAttached && (widthPx != lastDrawableWidth || heightPx != lastDrawableHeight) {
      // Synchronously detach wgpu::Surface BEFORE mutating CAMetalLayer.drawableSize so the
      // 120Hz gameplay thread cannot race in get_current_texture() during rotation/resize.
      detachSurfaceSync()
    }

    if !surfaceAttached {
      hostView.metalLayer.drawableSize = CGSize(width: CGFloat(widthPx), height: CGFloat(heightPx))
      let layerPtr = Unmanaged.passUnretained(hostView.metalLayer).toOpaque()
      if aao_render_attach_metal_layer(layerPtr, widthPx, heightPx) == 0 {
        surfaceAttached = true
        lastDrawableWidth = widthPx
        lastDrawableHeight = heightPx
        startDisplayLink()
      }
    }
  }

  private func detachSurfaceSync() {
    stopDisplayLink()
    hostView.resetPointers()
    if surfaceAttached {
      _ = aao_render_detach_surface()
      surfaceAttached = false
      lastDrawableWidth = 0
      lastDrawableHeight = 0
    }
  }

  private func startDisplayLink() {
    guard displayLink == nil else { return }
    let link = CADisplayLink(target: self, selector: #selector(onDisplayLinkTick))
    if #available(iOS 15.0, *) {
      link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
    }
    link.add(to: .main, forMode: .common)
    displayLink = link
  }

  private func stopDisplayLink() {
    displayLink?.invalidate()
    displayLink = nil
  }

  @objc private func onDisplayLinkTick() {
    // Signal-only wakeup: NEVER run wgpu rendering on the UI main thread.
    aao_render_notify_vsync()
  }

  internal func pauseForFocusLoss(reason: String) {
    _ = aao_audio_pause()
    onLifecycleEvent([
      "type": "backgroundPaused",
      "detail": reason,
    ])
  }

  private func installAppLifecycleObservers() {
    backgroundObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.willResignActiveNotification,
      object: nil,
      queue: .main
    ) { [weak self] _ in
      guard let self, self.window != nil else { return }
      self.pauseForFocusLoss(reason: "will_resign_active")
      self.detachSurfaceSync()
    }

    foregroundObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.didBecomeActiveNotification,
      object: nil,
      queue: .main
    ) { [weak self] _ in
      guard let self, self.window != nil else { return }
      self.updateScaleAndSurface()
    }
  }

  private func teardownObservers() {
    if let obs = backgroundObserver {
      NotificationCenter.default.removeObserver(obs)
      backgroundObserver = nil
    }
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
      foregroundObserver = nil
    }
  }
}
