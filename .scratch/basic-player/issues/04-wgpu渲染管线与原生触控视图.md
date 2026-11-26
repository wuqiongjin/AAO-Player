# 04: `wgpu` 渲染管线与原生触控视图（`aao-render` + Bridge）

- **Type**: `feature`
- **Status**: `open`
- **Blocked by**: `01`, `02`, `03`
- **Milestone**: M0

## 目标

打通 M0 垂直切片：在 RN 页面内切入全屏原生视图（Android `SurfaceView` / iOS `MTKView`），由 Rust `wgpu` 以 120Hz 渲染游戏场地、音符与滑条带体，并将原生多点触控事件直接送入 Rust 核心。

## 范围

1. **原生视图与生命周期桥接（`modules/aao-engine-bridge`）**：
   - Android 暴露 `SurfaceView` 句柄、iOS 暴露 `MTKView` / `CAMetalLayer` 给 `wgpu`，正确处理前后台切换、横屏左右 180° 翻转与退出销毁（零显存泄漏）。
2. **原生多点触控直通**：
   - Android 采集 `MotionEvent`（含 `getHistoricalX/Y/EventTime` 高刷历史点），iOS 采集 `UITouch`（含 coalesced touches），携带纳秒级硬件时间戳直传 Rust 环形队列，不经过 RN JS 线程。
3. **手机与平板自适应场地几何**：
   - 表演背景全屏 `cover`；核心轨道与判定线以设计面（`1334×750` 基准）按高度比例居中；支持动态参数：**轨宽缩放**、**判定线纵移**、**音符大小**、**镜像**；采用 `sonolus-bandori-engine` 分段接近公式（接入 `TimeScaleTimeline`）。
4. **`wgpu` 渲染器与 WGSL 滑条带体**：
   - 移植 AAO Editor `simBandGpu.ts` 的抗锯齿积分带体着色器为 WGSL，支持 SP 曲线与倒流折返分割；实现单键/滑键/技能键/方向键/双押线/判定反馈特效/Combo 与基础 HUD 批处理绘制。
   - M0 先用极简程序化几何或占位纹理跑通整条链路（正式原创默认皮肤归票 07）。

## 锁测 / 验证

- 桌面 `wgpu` 离屏测试或单测锁住手机（20:9）与平板（4:3）几何投影、轨道映射与接近公式数值。
- 真机（Android 120Hz 手机 + iPad/平板）加载一张本地 JSON 谱面与 MP3 实测：全程稳定满帧、多指（≥6 指）同时按下无吞键、反复进退打歌页 20 次无崩溃/显存上涨。

## Comments
