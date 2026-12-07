# 04: `wgpu` 渲染管线与原生触控视图（`aao-render` + Bridge）

- **Type**: `feature`
- **Status**: `open`
- **Blocked by**: `01`, `02`, `03`, `13`
- **Milestone**: M0

## 目标

打通 M0 垂直切片：在 RN 页面内切入全屏原生视图（Android `SurfaceView` / iOS `MTKView`），由 Rust `wgpu` 以 120Hz 渲染游戏场地、音符与滑条带体，并将原生多点触控事件直接送入 Rust 核心。

## 范围

1. **原生视图与生命周期桥接（`modules/aao-engine-bridge`）**：
   - Android 暴露 `SurfaceView` 句柄、iOS 暴露 `MTKView` / `CAMetalLayer` 给 `wgpu`，正确处理前后台切换、横屏左右 180° 翻转与退出销毁（零显存泄漏）。
   - **Android 生命周期防崩与高刷护栏**：`surfaceDestroyed` 返回前必须**同步通知 Rust 销毁 `wgpu::Surface`**（保留 `Device/Queue` 与纹理以便回前台秒恢复，严禁在 `ANativeWindow` 释放后再 drop `Surface`）；显式向 Android `Surface`/窗口申请高刷（防国产机锁 60Hz）；`wgpu` 交换链设 `desired_maximum_frame_latency = 1`；进歌加载期预编译 Shader Pipeline（禁首帧懒编译掉帧）。
   - **零逐帧跨桥红线**：Combo / 分数 / 生命 / 判定字全部在 Rust `wgpu` 内绘制，FFI 仅在离散生命周期事件（`Ready / Paused / Finished / Failed / Error`）回调 RN。
2. **原生多点触控直通与线程边界**：
   - Android 采集 `MotionEvent`（含 `getHistoricalX/Y/EventTime` 高刷历史点，统一使用 `CLOCK_MONOTONIC` 口径的 `uptimeMillis` / API 34+ `eventTimeNanos`，严禁混用 `CLOCK_BOOTTIME`），iOS 采集 `UITouch`（含 coalesced touches，`mach_absolute_time` 同源时间戳）。
   - 采用清晰三线程模型：UI 线程通过固定容量 **SPSC 无锁环形队列**直传 `TouchEvent` 到 120Hz 打歌线程（`aao-judge` 与 `aao-render` 同驻该线程，无大锁竞争），不经过 RN JS 线程。
3. **手机与平板自适应场地几何**：
   - 表演背景全屏 `cover`；核心轨道与判定线以设计面（`1334×750` 基准）按高度比例居中；支持动态参数：**轨宽缩放**、**判定线纵移**、**音符大小**、**镜像**；采用 `sonolus-bandori-engine` 分段接近公式（从第一天即消费 `TimeScaleTimeline` 产出的 `visual_distance`）。
4. **`wgpu` 渲染器与 WGSL 滑条带体**：
   - 移植 AAO Editor `simBandGpu.ts` 的抗锯齿积分带体着色器为 WGSL，支持 SP 曲线与倒流折返分割；实现单键/滑键/技能键/方向键/双押线/判定反馈特效/Combo 与基础 HUD 批处理绘制。
   - **批处理与零帧内分配**：预分配复用动态顶点/实例缓冲（帧循环零堆分配、`queue.write_buffer` 批提交，整帧控制在个位数 Draw Call）；同一条半透明滑条的相邻段共享精确顶点，避免 SP 密集弯条接缝处 alpha 叠加发暗。
   - **首日消费真实素材**（2026-12-07 定案·用户）：直接用资源包里的真实皮肤图集与判定位图，禁止「占位纹理跑通后再换皮」——换皮会掩盖图集切图坐标、方向键墨迹缩进、`longNoteLine` / `simultaneous_line` 拼接、判定字八格布局（7 个文字区域 / 8 个逻辑判定字）这些真实差异。坐标一律取票 13 物化出的 `pack.json`，不在渲染层硬编码。

## 锁测 / 验证

- 桌面 `wgpu` 离屏测试或单测锁住手机（20:9）与平板（4:3）几何投影、轨道映射与接近公式数值。
- 图集消费锁：用真实皮肤包的 `pack.json` 断言精灵矩形全部落在图集边界内、方向键墨迹缩进生效、8 个逻辑判定字（`PERFECT` / `GREAT` / `GOOD` / `BAD` / `MISS` / `SLOW` / `FAST` / `AUTO`）均有可绘制坐标。
- 真机（Android 120Hz 手机 + iPad/平板）加载一张本地 JSON 谱面与真实 BGM 实测：全程稳定满帧、多指（≥6 指）同时按下无吞键、反复进退打歌页 20 次无崩溃/显存上涨。

## Comments

### 2026-12-07 判定字口径同步（用户定案）

- 判定字按 **8 个逻辑判定字** 验收（`PERFECT` / `GREAT` / `GOOD` / `BAD` / `MISS` / `SLOW` / `FAST` / `AUTO`）；图集实际是 7 个文字区域，`SLOW` 与 `FAST` 同区上下两格。
- 坐标仍只从票 13 的 `pack.json` 读取，不在渲染层硬编码。
