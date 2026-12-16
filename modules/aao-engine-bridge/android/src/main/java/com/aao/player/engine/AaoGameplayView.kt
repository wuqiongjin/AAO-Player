package com.aao.player.engine

import android.app.Activity
import android.app.Application
import android.content.Context
import android.os.Bundle
import android.content.ContextWrapper
import android.graphics.Color
import android.graphics.Rect
import android.os.Build
import android.view.Choreographer
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import expo.modules.kotlin.AppContext
import expo.modules.kotlin.viewevent.EventDispatcher
import expo.modules.kotlin.views.ExpoView

/**
 * Full-screen immersive Android `SurfaceView` hosting Rust `wgpu` (Vulkan) at 120Hz.
 *
 * Guardrails (Ticket 04):
 * - `Choreographer` ONLY signals VSync wakeup to the dedicated Rust gameplay thread (never renders on UI thread).
 * - `surfaceDestroyed` synchronously waits for `nativeRenderDetachSurface()` before returning to Android.
 * - Multi-touch `MotionEvent` (including `historySize` high-rate samples) pushes directly into Rust's
 *   lock-free SPSC ring buffer using `CLOCK_MONOTONIC` timestamps and physical pixel coordinates.
 * - Discrete safe-area insets (cutouts/notches) are forwarded only on layout/rotation changes.
 */
class AaoGameplayView(
  context: Context,
  appContext: AppContext,
) : ExpoView(context, appContext), SurfaceHolder.Callback, Choreographer.FrameCallback {

  val onLifecycleEvent by EventDispatcher()

  // Ensure Android requestLayout()/forceLayout() propagates measure & layout to the child SurfaceView
  // under React Native Fabric / ExpoView (ExpoView defaults this to false).
  override val shouldUseAndroidLayout: Boolean = true

  private var vsyncActive = false
  private var surfaceAttached = false
  private var powerSavingsDisabled = false
  private var registeredApp: Application? = null
  private var hostActivityCallbacks: Application.ActivityLifecycleCallbacks? = null
  private val rehideSystemBarsRunnable = Runnable {
    if (isAttachedToWindow) {
      setImmersiveSystemBars(hidden = true)
    }
  }

  private val surfaceView = object : SurfaceView(context) {
    override fun onTouchEvent(event: MotionEvent): Boolean {
      dispatchRawMultiTouch(event)
      return true
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
      super.onLayout(changed, left, top, right, bottom)
      if (changed && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val w = (right - left).coerceAtLeast(0)
        val h = (bottom - top).coerceAtLeast(0)
        if (w > 0 && h > 0) {
          // Android 10+ enforces a 200dp per-edge cap on systemGestureExclusionRects;
          // center a <=200dp band around the judgement line (~77% height) to avoid bottom-only truncation.
          val maxExclusionPx = (200f * resources.displayMetrics.density).toInt().coerceIn(1, h)
          val lineY = (h * 0.77f).toInt()
          val topPx = (lineY - maxExclusionPx / 2).coerceIn(0, (h - maxExclusionPx).coerceAtLeast(0))
          val bottomPx = (topPx + maxExclusionPx).coerceAtMost(h)
          systemGestureExclusionRects = listOf(Rect(0, topPx, w, bottomPx))
        }
      }
    }
  }

  init {
    surfaceView.layoutParams = LinearLayout.LayoutParams(
      LayoutParams.MATCH_PARENT,
      LayoutParams.MATCH_PARENT,
    )
    surfaceView.isFocusable = true
    surfaceView.isFocusableInTouchMode = true
    surfaceView.holder.addCallback(this)
    addView(surfaceView)

    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      val cutout = insets.getInsets(WindowInsetsCompat.Type.displayCutout())
      AaoEngineNative.nativeRenderSetSafeInsets(
        cutout.left.toFloat(),
        cutout.top.toFloat(),
        cutout.right.toFloat(),
        cutout.bottom.toFloat(),
      )
      if (
        insets.isVisible(WindowInsetsCompat.Type.statusBars()) ||
        insets.isVisible(WindowInsetsCompat.Type.navigationBars())
      ) {
        removeCallbacks(rehideSystemBarsRunnable)
        postDelayed(rehideSystemBarsRunnable, 1200L)
      }
      WindowInsetsCompat.CONSUMED
    }
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    AaoEngineNative.setLifecycleListener { code, detail ->
      val type = when (code) {
        0 -> "ready"
        1 -> "paused"
        2 -> "finished"
        3 -> "failed"
        5 -> "pauseRequested"
        else -> "error"
      }
      onLifecycleEvent(mapOf("type" to type, "detail" to detail))
    }
    installActivityLifecycleObserver()
    setImmersiveSystemBars(hidden = true)
    requestHighestDisplayRefreshRate()
    ViewCompat.requestApplyInsets(this)
  }

  override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
    super.onWindowFocusChanged(hasWindowFocus)
    if (hasWindowFocus) {
      setImmersiveSystemBars(hidden = true)
      requestHighestDisplayRefreshRate()
      surfaceView.holder.surface?.let { surface ->
        if (surface.isValid) {
          requestSurfaceFrameRate(surface)
        }
      }
    } else if (isAttachedToWindow) {
      pauseForFocusLoss("window_focus_lost")
    }
  }

  override fun onDetachedFromWindow() {
    teardownActivityLifecycleObserver()
    removeCallbacks(rehideSystemBarsRunnable)
    stopVsync()
    if (surfaceAttached) {
      AaoEngineNative.nativeRenderDetachSurface()
      surfaceAttached = false
    }
    AaoEngineNative.setLifecycleListener(null)
    restoreDisplayFrameRateDefaults()
    setImmersiveSystemBars(hidden = false)
    super.onDetachedFromWindow()
  }

  override fun surfaceCreated(holder: SurfaceHolder) {
    val surface = holder.surface ?: return
    requestSurfaceFrameRate(surface)
    val w = surfaceView.width.coerceAtLeast(1)
    val h = surfaceView.height.coerceAtLeast(1)
    if (AaoEngineNative.nativeRenderAttachSurface(surface, w, h) == 0) {
      surfaceAttached = true
      requestSurfaceFrameRate(surface)
      startVsync()
    }
  }

  override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
    if (width <= 0 || height <= 0) return
    val surface = holder.surface ?: return
    requestSurfaceFrameRate(surface)
    if (!surfaceAttached) {
      if (AaoEngineNative.nativeRenderAttachSurface(surface, width, height) == 0) {
        surfaceAttached = true
        requestSurfaceFrameRate(surface)
        startVsync()
      }
    } else {
      AaoEngineNative.nativeRenderResizeSurface(width, height)
    }
  }

  override fun surfaceDestroyed(holder: SurfaceHolder) {
    stopVsync()
    if (surfaceAttached) {
      // Synchronous handshake: blocks until gameplay thread drops wgpu::Surface before OS frees ANativeWindow.
      AaoEngineNative.nativeRenderDetachSurface()
      surfaceAttached = false
    }
  }

  override fun doFrame(frameTimeNanos: Long) {
    if (!vsyncActive) return
    // Signal-only wakeup: never run wgpu rendering on the UI thread.
    AaoEngineNative.nativeRenderNotifyVsync()
    Choreographer.getInstance().postFrameCallback(this)
  }

  private fun startVsync() {
    if (vsyncActive) return
    vsyncActive = true
    Choreographer.getInstance().postFrameCallback(this)
  }

  private fun stopVsync() {
    if (!vsyncActive) return
    vsyncActive = false
    Choreographer.getInstance().removeFrameCallback(this)
  }

  private fun dispatchRawMultiTouch(event: MotionEvent) {
    val actionMasked = event.actionMasked
    val actionIndex = event.actionIndex
    val pointerCount = event.pointerCount

    when (actionMasked) {
      MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
        val tsNs = eventTimeMonotonicNs(event)
        val pid = event.getPointerId(actionIndex)
        AaoEngineNative.nativeRenderPushTouch(
          pid,
          PHASE_DOWN,
          event.getX(actionIndex),
          event.getY(actionIndex),
          tsNs,
          false,
        )
      }
      MotionEvent.ACTION_MOVE -> {
        val historySize = event.historySize
        for (h in 0 until historySize) {
          val hTsNs = historicalEventTimeMonotonicNs(event, h)
          for (p in 0 until pointerCount) {
            AaoEngineNative.nativeRenderPushTouch(
              event.getPointerId(p),
              PHASE_MOVE,
              event.getHistoricalX(p, h),
              event.getHistoricalY(p, h),
              hTsNs,
              true,
            )
          }
        }
        val tsNs = eventTimeMonotonicNs(event)
        for (p in 0 until pointerCount) {
          AaoEngineNative.nativeRenderPushTouch(
            event.getPointerId(p),
            PHASE_MOVE,
            event.getX(p),
            event.getY(p),
            tsNs,
            false,
          )
        }
      }
      MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
        val tsNs = eventTimeMonotonicNs(event)
        val pid = event.getPointerId(actionIndex)
        AaoEngineNative.nativeRenderPushTouch(
          pid,
          PHASE_UP,
          event.getX(actionIndex),
          event.getY(actionIndex),
          tsNs,
          false,
        )
      }
      MotionEvent.ACTION_CANCEL -> {
        val tsNs = eventTimeMonotonicNs(event)
        for (p in 0 until pointerCount) {
          AaoEngineNative.nativeRenderPushTouch(
            event.getPointerId(p),
            PHASE_CANCEL,
            event.getX(p),
            event.getY(p),
            tsNs,
            false,
          )
        }
      }
    }
  }

  private fun eventTimeMonotonicNs(event: MotionEvent): Long {
    // Both `eventTimeNanos` (API 34+) and `eventTime * 1_000_000` use CLOCK_MONOTONIC (uptime),
    // strictly matching `aao-audio`'s `clock_gettime(CLOCK_MONOTONIC)`.
    return if (Build.VERSION.SDK_INT >= 34) {
      event.eventTimeNanos
    } else {
      event.eventTime * 1_000_000L
    }
  }

  private fun historicalEventTimeMonotonicNs(event: MotionEvent, pos: Int): Long {
    return if (Build.VERSION.SDK_INT >= 34) {
      event.getHistoricalEventTimeNanos(pos)
    } else {
      event.getHistoricalEventTime(pos) * 1_000_000L
    }
  }

  private fun requestSurfaceFrameRate(surface: Surface) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      try {
        surface.setFrameRate(
          120f,
          Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
          Surface.CHANGE_FRAME_RATE_ALWAYS,
        )
      } catch (_: Throwable) {}
    } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      try {
        surface.setFrameRate(120f, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE)
      } catch (_: Throwable) {}
    }
  }

  private fun requestHighestDisplayRefreshRate() {
    val activity = findActivity(context) ?: return
    val window = activity.window ?: return
    val display = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      activity.display
    } else {
      @Suppress("DEPRECATION")
      window.windowManager.defaultDisplay
    } ?: return
    val bestMode = display.supportedModes.maxByOrNull { it.refreshRate } ?: return
    val params = window.attributes
    var changed = false
    if (params.preferredDisplayModeId != bestMode.modeId) {
      params.preferredDisplayModeId = bestMode.modeId
      changed = true
    }
    if (params.preferredRefreshRate != bestMode.refreshRate) {
      params.preferredRefreshRate = bestMode.refreshRate
      changed = true
    }
    if (Build.VERSION.SDK_INT >= 35) {
      // Disable Android 15 dVRR power-saving frame-rate reduction during gameplay (AOSP/standard ROMs).
      if (params.isFrameRatePowerSavingsBalanced || !powerSavingsDisabled) {
        params.setFrameRatePowerSavingsBalanced(false)
        powerSavingsDisabled = true
        changed = true
      }
      surfaceView.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_HIGH
      requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_HIGH
      window.decorView.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_HIGH
    }
    if (changed) {
      window.attributes = params
    }
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
  }

  private fun restoreDisplayFrameRateDefaults() {
    val activity = findActivity(context) ?: return
    val window = activity.window ?: return
    if (Build.VERSION.SDK_INT >= 35) {
      if (powerSavingsDisabled) {
        val params = window.attributes
        params.setFrameRatePowerSavingsBalanced(true)
        window.attributes = params
        powerSavingsDisabled = false
      }
      window.decorView.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
    }
  }

  @Suppress("DEPRECATION")
  private fun setImmersiveSystemBars(hidden: Boolean) {
    val activity = findActivity(context) ?: return
    val window = activity.window ?: return
    WindowCompat.setDecorFitsSystemWindows(window, false)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val attrs = window.attributes
      val targetCutoutMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
      } else {
        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
      }
      if (attrs.layoutInDisplayCutoutMode != targetCutoutMode) {
        attrs.layoutInDisplayCutoutMode = targetCutoutMode
        window.attributes = attrs
      }
    }
    window.statusBarColor = Color.TRANSPARENT
    window.navigationBarColor = Color.TRANSPARENT
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isStatusBarContrastEnforced = false
      window.isNavigationBarContrastEnforced = false
    }
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    if (hidden) {
      controller.systemBarsBehavior =
        WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      controller.hide(WindowInsetsCompat.Type.systemBars())
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      controller.show(WindowInsetsCompat.Type.systemBars())
    }
  }

  private fun pauseForFocusLoss(reason: String) {
    AaoEngineNative.nativeAudioPause()
    onLifecycleEvent(mapOf("type" to "backgroundPaused", "detail" to reason))
  }

  private fun installActivityLifecycleObserver() {
    if (hostActivityCallbacks != null) return
    val hostActivity = findActivity(context) ?: return
    val app = hostActivity.application ?: return
    val callbacks = object : Application.ActivityLifecycleCallbacks {
      override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
      override fun onActivityStarted(activity: Activity) {}
      override fun onActivityResumed(activity: Activity) {}
      override fun onActivityPaused(activity: Activity) {
        if (activity === hostActivity) {
          pauseForFocusLoss("activity_paused")
        }
      }
      override fun onActivityStopped(activity: Activity) {}
      override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
      override fun onActivityDestroyed(activity: Activity) {}
    }
    app.registerActivityLifecycleCallbacks(callbacks)
    registeredApp = app
    hostActivityCallbacks = callbacks
  }

  private fun teardownActivityLifecycleObserver() {
    val callbacks = hostActivityCallbacks ?: return
    registeredApp?.unregisterActivityLifecycleCallbacks(callbacks)
    registeredApp = null
    hostActivityCallbacks = null
  }

  private fun findActivity(ctx: Context): Activity? {
    var current: Context? = ctx
    while (current is ContextWrapper) {
      if (current is Activity) return current
      current = current.baseContext
    }
    return appContext.currentActivity
  }

  companion object {
    private const val PHASE_DOWN = 0
    private const val PHASE_MOVE = 1
    private const val PHASE_UP = 2
    private const val PHASE_CANCEL = 3
  }
}
