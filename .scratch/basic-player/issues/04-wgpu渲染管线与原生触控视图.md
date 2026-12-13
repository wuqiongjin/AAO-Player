# 04: `wgpu` 渲染管线与原生触控视图（`aao-render` + Bridge）

- **Type**: `feature`
- **Status**: `resolved`
- **Blocked by**: `01`, `02`, `03`, `13`
- **Milestone**: M0

## 目标

打通 M0 垂直切片：在 RN 页面内切入全屏原生视图（Android `SurfaceView` / iOS `UIView`+`CAMetalLayer`），由 Rust `wgpu` 以 120Hz 渲染游戏场地、音符与滑条带体，并将原生多点触控事件直接送入 Rust 核心。

## 范围

1. **原生视图与生命周期桥接（`modules/aao-engine-bridge`）**：
   - Android 暴露 `SurfaceView` 句柄（`wgpu` `vulkan` 后端）、iOS 暴露 `UIView` 直挂 `CAMetalLayer`（`wgpu` `metal` 后端，配 `CADisplayLink` 120Hz `preferredFrameRateRange` 与 `CADisableMinimumFrameDurationOnPhone = true`，避免 `MTKView` 内部 drawable 生命周期与 `wgpu` 交换链冲突；Podspec 链接 `Metal` / `QuartzCore`），正确处理前后台切换、横屏左右 180° 翻转与退出销毁（零显存泄漏）。
   - **双端生命周期防崩与高刷护栏**：
     - Android `surfaceDestroyed` 与 iOS `willMove(toWindow: nil)` / `layoutSubviews`（`drawableSize` 变更）返回前都必须与 120Hz 打歌线程完成**同步暂停/销毁/重建握手**（严禁底层 `ANativeWindow` / `CAMetalLayer` 失效后才 drop `wgpu::Surface`）；
     - 区分「前后台/180° 旋转重建 Surface」与「退出打歌页」：退出打歌页时 `join` 停掉打歌线程并释放 `Surface`、谱面与 BGM，但全局单例复用 `Device / Queue / Pipelines` 并按路径缓存纹理（换肤才替换），防安卓部分 Vulkan 驱动反复建毁 Device 显存泄漏并支持二次进歌秒开；
     - iOS `CADisplayLink` 与 Android `Choreographer` 仅作轻量 VSync 唤醒信号器通知打歌线程取帧，**严禁在 UI 主线程回调里直接执行 `wgpu` 渲染**；Android 显式向 `Surface`/窗口申请高刷（防国产机锁 60Hz）；`wgpu` 交换链设 `desired_maximum_frame_latency = 1`；进歌加载期预编译 Shader Pipeline；
     - 打歌页采用**真全屏沉浸式**（绕过 `SafeAreaView`、隐藏状态栏/导航栏），仅在布局/翻转变化时离散传入 `safe_insets_px` 供顶栏 HUD 避让刘海/挖孔/圆角。
   - **零逐帧跨桥红线**：Combo / 分数 / 生命 / 判定字全部在 Rust `wgpu` 内绘制，FFI 仅在离散生命周期事件（`Ready / Paused / Finished / Failed / Error`）回调 RN。
2. **原生多点触控直通与线程边界**：
   - Android 采集 `MotionEvent`（含 `getHistoricalX/Y/EventTime` 高刷历史点，统一使用 `CLOCK_MONOTONIC` 口径的 `uptimeMillis` / API 34+ `eventTimeNanos`，严禁混用 `CLOCK_BOOTTIME`），iOS 采集 `UITouch`（含 coalesced touches，`mach_absolute_time` 同源时间戳）。
   - 统一 `TouchEvent` 坐标为视图**物理像素**（与 `surface_w × surface_h` 同系；iOS `UITouch.location(in:)` 乘 `contentScaleFactor`），保留原始 `(pointer_id, phase, x_px, y_px, host_time_ns)` 不提前离散成轨号以直接衔接票 05；
   - 采用清晰三线程模型：UI 线程通过固定容量（**≥1024–2048 槽**，防 6–10 指 240Hz 历史点突发溢出）**SPSC 无锁环形队列**直传 `TouchEvent` 到 120Hz 打歌线程（`aao-judge` 与 `aao-render` 同驻该线程，无大锁竞争），不经过 RN JS 线程；同时将 `aao-audio` 文件解码移到 `Mutex<AudioEngine>` 锁外（仅短锁发 `Swap*` 命令），避免后台加载切包阻塞打歌线程触发键音。
3. **手机与平板自适应场地几何**：
   - 表演背景全屏 `cover`（不留黑边）；核心轨道与判定线以设计面（`1334×750`）居中，**水平基线取 `scale_x = min(H/750, W/1334)`**（20:9 手机按屏高缩放，4:3 / 3:2 平板自动收束到屏宽内防 0/6 轨与场地图溢边），**判定线纵深保持按屏高 `laneHeight = 0.82 × H`**（保持消失点 `(centerX, 0)` 共线，场地图车道线与音符全段精确重合）。
   - 支持动态参数：**轨宽缩放**、**判定线纵移**、**音符大小**、**镜像**（并顺手在渲染配置结构预留票 06 的 `slideOpacity`、`bgBrightness`、`simultaneousClickLines` 三个标量，默认 `0.8` / `1.0` / `true`）；采用 `sonolus-bandori-engine` 分段接近公式（从第一天即消费 `TimeScaleTimeline` 产出的 `visual_distance`）。
4. **`wgpu` 渲染器与 WGSL 滑条带体**：
   - **非 sRGB 混合口径与 WGSL 滑条带体**：`wgpu` 表面格式统一剥离 sRGB 后缀（`Bgra8Unorm` / `Rgba8Unorm`），纹理按 `Rgba8Unorm` 上传，保持与官方游戏 / Canvas2D 一致的 sRGB 空间混合；移植 AAO Editor `simBandGpu.ts` 的抗锯齿积分带体着色器为 WGSL（1025×6 `R32Float` LUT 声明 `filterable: false` + `textureLoad` 兼容移动 GPU + `splitBandAtFolds` 折返切分 + 相邻段整数行中心归属零接缝），直接以标准 `SrcAlpha / OneMinusSrcAlpha` 绘制到主 RenderPass（同色/折返自叠与编辑器离屏口径数学等价，异色交叉为自然半透明透叠，省去移动端离屏带宽）；实现单键/滑键/技能键/方向键/双押线/判定反馈特效/长条按住环/Combo 与基础 HUD 批处理绘制。
   - **O(1) 批处理、内置轻量字形与零帧内分配**：预分配复用动态顶点/实例缓冲（帧循环零堆分配、`queue.write_buffer` 批提交），按纹理槽合批使整帧保持 **O(1) 常数级 Draw Call**（约 12–18 次，不随音符/粒子数增长；不做过度设计的运行时动态装箱合图，仅将 1×1 白块 + 径向渐变圆 + 内置位图字形合入 1 张小纹理；精灵着色器支持 `source-atop` 染色模式直接吃 `particles.png`，省掉离屏染色缓存）。顶栏 HUD 外框/填充条/星流/暂停钮/`AUTO LIVE` 消费真实 `game-ui` 素材；官方缺失的顶栏 7 位分数数字、生命数字、`C/B/A/S/SS` 刻度字及调试 FPS/指数字由内置位图字形图集一次性上传，帧循环零分配、零 JS。
   - **票 04 交互与验证驱动（票 05 判定核落地前）**：内置 **Auto 视觉回放模式**（按音频主时钟驱动过线特效、长条按住环、Combo、8 格判定字、分数条及可选 `auto_key_sound_events` 键音），并叠加**独立的多点触控实时视觉反馈**（SPSC 触控队列直接驱动轨道光束高亮、判定线触控指示与活跃指数字/FPS 调试角标），同票端到端验收整套渲染与 ≥6 指直传不吞键。
   - **首日消费真实素材**（2026-12-07 定案·用户）：直接用资源包里的真实皮肤图集与判定位图，禁止「占位纹理跑通后再换皮」——换皮会掩盖图集切图坐标、方向键墨迹缩进、`longNoteLine` / `simultaneous_line` 拼接、判定字八格布局（7 个文字区域 / 8 个逻辑判定字）这些真实差异。坐标一律取票 13 物化出的 `pack.json`，不在渲染层硬编码。

## 锁测 / 验证

- **双层自动化锁测**（不依赖容器内 Vulkan ICD）：
  1. **无 GPU 必跑层**（`cargo test -p aao-render`）：锁住手机（20:9）与平板（4:3 / 3:2）几何投影、动态参数、轨道映射、`TimeScaleTimeline` 分段接近公式、带体折返切分与顶点生成；用 `wgpu` 内置 `naga` 静态解析校验全部 WGSL 着色器。
  2. **图集消费锁**：用真实皮肤包与 `game-ui` 的 `pack.json` 断言精灵矩形全部落在图集边界内、方向键墨迹缩进生效、8 个逻辑判定字（`PERFECT` / `GREAT` / `GOOD` / `BAD` / `MISS` / `SLOW` / `FAST` / `AUTO`）均有可绘制坐标。
  3. **`wgpu` 离屏渲染冒烟层**：自动探测可用 GPU/软件适配器并实际离屏出图断言；无适配器时显式跳过（设置 `AAO_REQUIRE_GPU=1` 时缺适配器硬失败）。
- **真机实测（Android 120Hz 手机 + iPad/平板）**：Debug 测试媒体接入社区谱 **`150030`**（*Retribution ~ Cycle of Redemption ~*，Lv.35，含自定义音频，覆盖密集音符/方向键/滑条/SP/变速折返，除越界轨外全覆盖）与 `bgm001` 官谱对照（仅 Debug 嵌入，Release 闸门拦死）；实测全程稳定满帧、≥6 指同时按下无吞键、反复进退打歌页 20 次无崩溃/显存上涨。

## Comments

### 2026-12-07 判定字口径同步（用户定案）

- 判定字按 **8 个逻辑判定字** 验收（`PERFECT` / `GREAT` / `GOOD` / `BAD` / `MISS` / `SLOW` / `FAST` / `AUTO`）；图集实际是 7 个文字区域，`SLOW` 与 `FAST` 同区上下两格。
- 坐标仍只从票 13 的 `pack.json` 读取，不在渲染层硬编码。

### 2026-12-08 开工前对齐（用户定案 Q1–Q6）

- **Q1 手机/平板几何口径（~~定案·用户 2026-12-08~~ · 2026-12-09 作废）**：~~表演背景全屏 `cover`；轨道水平基线取 `scale_x = min(H/750, W/1334)` 防 4:3/3:2 平板外轨溢边，判定线纵深保持按屏高 `0.82 × H`（保持消失点与场地图车道线严格重合），叠加轨宽缩放 / 判定线纵移 / 音符大小 / 镜像。~~
  **作废原因**：`0.82 × H` 与官方实测不符（平板低 6.2%、手机低 5.2%），轨宽在手机档偏宽 24%。判定线纵深 / 轨宽 / 场地图尺寸改由 [票 14](./14-官方打歌画面几何标定与判定线基准修正.md) 的分档口径接管。
  **仍然有效**：背景全屏 `cover`、消失点共线、以及「轨宽缩放 / 判定线纵移 / 音符大小 / 镜像」四个可调项（其中纵移与轨宽的语义与范围由票 14 重新定案：纵移改绝对值 `65–90%`，轨宽乘数收窄到 `0.85–1.25`）。
- **Q2 交互与验证驱动（定案·用户 2026-12-08）**：票 05 判定核落地前，票 04 内置 Auto 视觉回放模式（过线特效、按住环、Combo、8 格判定字、分数条、可选自动键音），并叠加独立多指触控轨道光束 + 活跃指数字/FPS 调试角标。
- **Q3 测试谱面（定案·用户 2026-12-08）**：压测谱采用 Bestdori 社区谱 **`150030`**（含音频，覆盖除越界轨外几乎全部复杂特性）+ `bgm001` 官谱对照，落 `.local-assets/test-media/`（仅 Debug 嵌入，Release 闸门拦截）。后续另开专门的「谱面压力测试」票覆盖越界轨与极限压测。
- **Q4 顶栏 HUD 数字与文本（定案·用户 2026-12-08）**：外框/填充/星流/暂停/`AUTO LIVE` 走真实 `game-ui` 素材；官方缺失的顶栏分数数字、生命数字、`C/B/A/S/SS` 刻度字与调试数字走 Rust 内置轻量位图字形图集（加载期一次上传，帧循环零分配、零 JS）。
- **Q5 带体合成与双端渲染后端（定案·用户 2026-12-08）**：WGSL 带体直接以 `SrcAlpha / OneMinusSrcAlpha` 绘制到主 RenderPass（保留 1025×6 LUT、抗锯齿积分、`splitBandAtFolds` 与零接缝行中心归属，省去移动端离屏带宽）；iOS 采用 `UIView` + `CAMetalLayer` + `CADisplayLink` 120Hz（并写入 `CADisableMinimumFrameDurationOnPhone = true`）；Android M0 先纯 `vulkan` 后端。
- **Q6 票 03 收口与无 GPU 测试策略（定案·用户 2026-12-08）**：票 03 结票标 `resolved`；暂不在 `.ide/Dockerfile` 强制内置 `mesa-vulkan-drivers`（lavapipe），采用「无 GPU 必跑层（含 `naga` 着色器静态校验）+ 有适配器自动跑 `wgpu` 离屏层」双层锁测。

### 2026-12-08 开工前自检补充（用户确认）

- **色彩空间**：`wgpu` 表面格式剥离 sRGB 后缀（`Bgra8Unorm` / `Rgba8Unorm`），纹理按 `Rgba8Unorm` 上传，避免线性混合导致半透明带体与粒子发灰/偏亮。
- **双端同步护栏与线程边界**：iOS `CAMetalLayer`（`willMove(toWindow: nil)` / `layoutSubviews` 改 `drawableSize`）与 Android `surfaceDestroyed` 对称做同步握手；`CADisplayLink` / `Choreographer` 只做 VSync 唤醒信号器不在主线程跑渲染；退歌 `join` 线程并释放 `Surface`/谱面/BGM，但单例复用 `Device/Queue/Pipelines` + 按路径缓存纹理防 20 次进退触发驱动泄漏。
- **安全区、触控单位与锁解耦**：真全屏沉浸式打歌 + 离散传入 `safe_insets_px` 避让挖孔；`TouchEvent` 统一视图物理像素且保留原始数据，SPSC ≥1024–2048 槽；`aao-audio` 文件解码移到 `Mutex<AudioEngine>` 锁外防阻塞打歌线程。
- **管线与兼容口径**：`R32Float` LUT 必须 `filterable: false` + `textureLoad`；Draw Call 目标调整为 O(1) 常数级（~12–18 次）避免过度设计运行时装箱；精灵着色器内置 `source-atop` 染色直吃 `particles.png`；渲染配置顺手预留 `slideOpacity` / `bgBrightness` / `simultaneousClickLines` 衔接票 06。

### 2026-12-08 Android 真机验收排查与修复

- **闪退（`NoSuchMethodError`）**：Release 构建开启 `enableMinifyInReleaseBuilds=true` 后，`modules/aao-engine-bridge/android/consumer-rules.pro` 仅保留了 `AaoEngineNative` 的 `native <methods>;`，导致 Rust JNI 回调 Kotlin 的 `@JvmStatic` 方法 `onNativeLifecycleEvent(ILjava/lang/String;)V` 被 R8 裁剪。已改为保留 `AaoEngineNative` / `AaoGameplayView` 全部成员，并在 `engine/aao-engine/src/android.rs` 回调异常分支补充 `env.exception_clear()` 防御。
- **测试谱面/BGM 未内置**：`modules/aao-engine-bridge/android/build.gradle` 原配置仅在 Debug 嵌入 `.local-assets/test-media/`，导致 `npm run apk:assets` 编出的免 Metro Release 验收包缺少 `150030` / `bgm001` 谱面与音频；现改为在 Debug 或显式 `AAO_EMBED_ASSETS=1` 时嵌入（未开 `AAO_EMBED_ASSETS=1` 的正式 Release 仍严格排除且受 `check-bundled-assets` 闸门拦截）。
- **无触控打击音**：属票 05（`aao-judge`）范围，M0 票 04 仅负责渲染与原始触控采集 + Auto 演示键音。
- **120Hz 空闲降 60Hz（ColorOS `VRR [OTI]`）**：真机 `logcat` 实测 ColorOS 触控空闲约 2.5s 后触发 `VRR [OTI]: handleIdle 0->1` 降至 60Hz。已在 `plugins/withAaoPlayerConfig.js` / `AndroidManifest.xml` 声明 `android:appCategory="game"`，并在 `AaoGameplayView.kt` 将 `Surface.setFrameRate` 切为 `FRAME_RATE_COMPATIBILITY_FIXED_SOURCE`（attach 前后与 `surfaceChanged` 均设置）且补齐 `preferredRefreshRate`。
- **顶部 36px 常驻暗条与布局/手势防护**：真机 `SurfaceFlinger` 与截屏实测触碰顶部边缘后 `MainActivity` 窗口 `TransparentRegion` 缩为 `[0, 36, 2412, 1080]`，顶部 36px 状态栏保护区盖住底层 `SurfaceView`；另 `logcat` 捕获到边缘触控被系统 `homegesture_displayid_0` 拦截并触发系统缩放动画。已在 `AaoGameplayView.kt` 补齐 `shouldUseAndroidLayout = true`、`LinearLayout.LayoutParams`、`isStatusBarContrastEnforced = false` + `LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS` + 失焦/insets 变化重隐藏系统栏、`systemGestureExclusionRects` 与 `WindowInsetsCompat.CONSUMED`，并在 `session.rs` 的 `present_surface_frame` 前校验 `frame.texture` 与 `surf` 宽高一致防止错位拉伸。
- **点击右上角「播放中卡住」**：真机 `dumpsys activity top` 与 `SurfaceFlinger` 实锤：点击右上角暂停热区确实触发了 `pauseBgm()` 与 `setMenuOpen(true)`，但 `SurfaceView` 在 `MainActivity` 上挖出了 `TransparentRegion [0, 36, 2412, 1080]`，而 RN `ReactViewGroup` 半透明遮罩（`rgba(6,10,20,0.78)`）不扣减透明区域，导致 `SurfaceFlinger` 把整个 `MainActivity` 裁切到只剩顶部 36px，暂停面板虽可点击却完全不可见（表现为画面与音乐一起卡住）。已将 `app/play.tsx` 暂停面板改为 `<Modal transparent statusBarTranslucent navigationBarTranslucent>` 独立窗口承载，并收紧右上角热区尺寸为 `48×48`。

### 2026-12-08 iOS 真机验收：侧载黑屏 + 红屏

- **症状**：dev / main 产出的未签名 IPA 侧载到 iPhone 后先黑屏，数秒后红屏 `No script URL provided ... unsanitizedScriptURLString = (null)`。
- **定位**：`fed9311` 把 `.github/workflows/ios-unsigned-ipa.yml` 的非 tag 构建从 `-configuration Release` 改成 `Debug`。解包实测该 IPA 含 `ip.txt`（`192.168.64.13`，Debug 真机构建指纹）与 `AAOPlayer.debug.dylib`，且**完全没有 `main.jsbundle`**；Expo 模板在 Debug 下 `SKIP_BUNDLING` 跳过 JS 打包，`AppDelegate` 的 `#if DEBUG` 又只连 Metro，真机必然拿不到 script URL。
- **修复**：非 tag 统一 `-configuration Release` + `AAO_EMBED_ASSETS=1`（与 Android 免 Metro 验收包同口径），`plugins/withAaoPlayerConfig.js` 的 `test-media` 嵌入条件同步放宽；打包阶段新增 `main.jsbundle` 存在、无 `ip.txt`、`aao-packs/test-media` 存在三条断言，防止再次产出需 Metro 的 IPA。

### 2026-12-09 iOS 真机验收：状态栏常驻 / 120Hz 锁 60 / 官方几何标定

验收包：`AAOPlayer-unsigned.ipa`（28.0 MB，Release，内嵌 `main.jsbundle` 与 `aao-packs/test-media`）。
构建基线（流水线日志 `11_Build unsigned AAOPlayer.app.txt`）：**Xcode 26.6 / `iphoneos26.5`**；`DTXcode=2660`、`DTPlatformVersion=26.5`。
设备：**iPad Pro 11"（2388×1668，120Hz ProMotion）+ iPadOS 18.1.1**；「限制帧速率」已关。

#### A. 顶部状态栏常驻（bug，待修）

- **现象**：打歌页顶部常驻系统状态栏（时间/日期/WiFi/电量），HUD 顶栏被压在其下方。
- **根因（已定位到具体机制）**：`react-native-screens` 在 `+load` 里**把全工程所有 `UIViewController` 的 `childViewControllerForStatusBarHidden/Style` 与 `childViewControllerForHomeIndicatorAutoHidden` 换成自己的实现**（`node_modules/react-native-screens/ios/UIViewController+RNScreens.mm`）。于是查询链变成：
  `ExpoRootViewController`（`prefersStatusBarHidden = RCTStatusBarAppearance.hidden`，被 swizzle 跳过）→ `RNSScreenStack` → 顶层 `RNSScreen.prefersStatusBarHidden = screenView.statusBarHidden`（默认 `false`）。
  因此 **`app/_layout.tsx` 里的 `<StatusBar hidden />` 在本栈内永远不会生效**，JS 状态栏 API 只对 RN `Modal` 的 `RCTFabricModalHostViewController` 有效。
- **排除项**：解包实测 IPA `Info.plist` 的 `UIViewControllerBasedStatusBarAppearance = true`、`CADisableMinimumFrameDurationOnPhone = true`、`UIRequiresFullScreen = true`，且 SDK 是 26.5（未触发 RN 在 iOS 27 SDK 下把 app-level API 变 no-op 的分支），故与 Info.plist、SDK 版本无关。
- **修复口径（本轮实现口径·待验收）**：native-stack 屏级选项
  `Stack screenOptions = { statusBarHidden: true, statusBarStyle: 'light', autoHideHomeIndicator: true }`
  （`expo-router` 的 `NativeStackView` 会把它透传给 `RNSScreen` 的 `statusBarHidden` / `homeIndicatorHidden`）。`<StatusBar hidden />` 保留，负责 Modal 呈现期的捕获状态。该路径是 VC-based appearance，同时是 iOS 27 下唯一可用的写法。
- **验证**：重出包后打歌页顶部无状态栏、底部无 home indicator；首页同样生效；再次弹出暂停面板不会闪回。

#### B. 120Hz 设备稳定 60 fps（bug，待定性）

- **现象**：HUD `FPS: 60` 稳定，`T` 持续走表（非卡死）。
- **已知事实**：设备面板 120Hz、限帧开关已关、`CADisableMinimumFrameDurationOnPhone=true`、`CADisplayLink.preferredFrameRateRange = (60,120,120)` 且先设后 `add`；Rust 侧 `fps_smoothed` 是打歌线程迭代频率的 EMA（`session.rs`），所以 60 表示**渲染循环本身**只有 60 次/秒，不是"显示 60"。
- **候选原因**（尚未区分，需探针）：
  1. 显示链路只来 60 tick（系统/场景限帧、低电量、热降频）；
  2. tick 120 但每帧 `get_current_texture → present` + CPU 耗时 > 8.33 ms，稳定隔一个 vsync 出一帧；
  3. `desired_maximum_frame_latency = 1` 使 wgpu-hal 把 `CAMetalLayer.maximumDrawableCount` 设为 **2**（`wgpu-hal-31.0.1/src/metal/surface.rs`），双缓冲余量为 0，任何抖动都掉 60；
  4. `VsyncSignal::wait_timeout` 的兜底 `Duration::from_millis(16)`（`session.rs`）恰好是 60Hz 周期，tick 丢失时会精确锁 60。
- **下一步（探针，待开工）**：Swift 侧每秒上报 `CADisplayLink` 实测间隔 + `screen.maximumFramesPerSecond`（新 FFI `aao_render_set_display_info`），HUD 扩为 `FPS/VS/MAX/FT/PF`；同时加 `desired_maximum_frame_latency` 的 1↔2 A/B 开关。

#### C. 判定线纵深与官方不符（已定案，转票 14 实现）

- 官方 iPad 截图实测判定线在 **0.7578 H**，原实现 `0.82 H` 低了 6.2%；用户感知的 `判定线纵移 -6%` 恰好等于 0.76，属于"手动补正"而非标定。
- 平板档可用「1334×750 设计面等比缩放 + 整面垂直居中、线在设计 y=615」复现到 1 px；**手机档（iPhone 14 Pro 录屏帧 0.7698 H / 8.61% W + 国服安卓原生两帧 0.7845 H / 8.82% W）与该模型冲突**，说明官方是手机 / 平板两套布局。
- 定案口径（用户 2026-12-09）：`W/H < 1.75` 用 `0.758 H / 11.56% W`，否则用 `0.777 H / 8.72% W`；纵移改绝对值、轨宽乘数收窄。实现与锁测见 [票 14](./14-官方打歌画面几何标定与判定线基准修正.md)；实测数据与方法见 [官方打歌画面几何实测](../../../docs/research/official-stage-geometry.md)。
- 连带发现（同票 14 一并修）：`PLAY_LINE_ASPECT = 38/1800` 写死，而 33 张官方 play line 高度 18–186 px 不等；`field_image_rect` 高度由 `lane_height` 推导导致场地图纵向拉伸，进而使贴图内烘焙的车道线与音符轨迹错位。


### 2026-12-13 Android ColorOS `VRR [OTI-HW]` 静置降 60Hz 根因确认与 Android 15 加固

- **真机复现与机制实锤（OnePlus PGP110，Android 15 / ColorOS 15）**：
  - `dumpsys SurfaceFlinger` 确认 `SurfaceView[com.aao.player/com.aao.player.MainActivity](BLAST)` 已正确带 `Frame Rate (Explicit): 120.00 Exact SeamedAndSeamless`，`displayManagerPolicy` 也锁定 `[120.00 Hz, 120.00 Hz]`。
  - `/my_product/etc/oplus_vrr_config.json` 与 `/system/framework/oplus-services.jar`（`OPlusExternalRefreshRateManager.handleTouchIdleState`）证实：ColorOS 的 `VRR [OTI-HW]` 仅对硬编码 `blacklist` 包名、非 0/1 ADFR 策略或系统权限 `notifyDisableOtiMode` 暂停；`android:appCategory="game"` 既不会触发 `TouchIdleShouldPause`，还会因设备属性 `ro.surface_flinger.game_default_frame_rate_override=60` 在 Android 15 `GameManagerService` 中挂载 `GameFrameRateOverrides={uid, 0 60}`（打歌页靠 `Surface.setFrameRate(120f)` 覆盖）。
  - 此前 `419baf3` 验收未复现是因为低亮度下（`< 4015`，如 `1501`）`TouchIdleHwBacklightEnough=false`，`VRR [OTI-HW]` 走 `isStateReady 0 -> keep rate`；当屏幕亮度 `>= 4015`（满亮度 `8187` 下约 49%）且无触控输入超过 `3500ms` 时，`VRR [OTI-HW]` 会绕过 AOSP `DisplayModeDirector` 与 `Surface.setFrameRate`，直接调用 `DisplayModeController::setDesiredMode(60.00 Hz)` 降频（下次触控 `ACTION_DOWN` 立即在下一帧恢复 `120.00 Hz`；音频与触控判定时钟均走 `CLOCK_MONOTONIC`，不受显示降帧影响）。
- **验证结论与取舍**：
  - 实测在 Android 15 真机叠加 `preferredMinDisplayRefreshRate`、`setFrameRatePowerSavingsBalanced(false)`、`View.REQUESTED_FRAME_RATE_CATEGORY_HIGH`、`GameManager.setGameState(MODE_GAMEPLAY_UNINTERRUPTIBLE)` 与 `android:allowGameFpsOverride="false"` 后，均无法阻止 ColorOS 固件层 `VRR [OTI-HW]` 在高亮度静置 3.5 秒后切回 60Hz；
  - 不采用脱离 `Choreographer` + `PresentMode::Mailbox` 空刷 120fps 的伪方案（硬件刷新率仍为 60Hz，只会导致 HUD 虚报 `FPS: 120`、功耗翻倍与呈现抖动）。
- **本轮工程加固（`AaoGameplayView.kt`）**：保留 `Choreographer` + `PresentMode::AutoVsync`，并在 API 35+ 补充 `WindowManager.LayoutParams.setFrameRatePowerSavingsBalanced(false)` 与 `View.REQUESTED_FRAME_RATE_CATEGORY_HIGH`（退歌 `onDetachedFromWindow` 恢复默认值），用于防止标准 Android 15 / dVRR 机型在打歌期间启用动态省电降帧。

### 2026-12-13 真机验收收口（用户确认，结票）

- **§A 状态栏 / home indicator**：已修复（native-stack 屏级 `statusBarHidden` / `autoHideHomeIndicator`，`3c88b4e`），iOS 真机复验通过，打歌页与首页均无状态栏、底部无 home indicator。
- **§B 120Hz**：iOS 真机确认**稳定 120 fps**。旁证：本文 2026-12-09 那张旧包截图 HUD 为 `FPS:60 / DL:8.3 / WORK:16.7` —— display link 已是 120 Hz 节拍、单帧 CPU+acquire 合计 16.7 ms，正落在候选原因 **#3**（`desired_maximum_frame_latency = 1` → Metal drawable 只有 2 张、双缓冲余量为 0）；改 `2`（三缓冲）后消除。
- **§B 未做的部分**：原提议的 `MAX`（`UIScreen.maximumFramesPerSecond` 上报）没有实现——`DL` 实测 8.3 ms 已能区分「系统限帧」与「我们自己掉帧」，不再补探针。
- **Android（ColorOS `VRR [OTI-HW]`）**：**接受现状，作为已知限制留档**（见上一条 2026-12-13 根因分析）：高亮度静置约 3.5 s 由固件层降 60 Hz，下一次触控立即恢复 120 Hz；已做 API 35+ 标准加固，不再与其对抗。判定与音频时钟均走 `CLOCK_MONOTONIC`，不受显示降帧影响。
- **未单独复测项**：多指直传（≥6 指）与反复进退打歌页 20 次沿用 2026-12-08 Android 验收（`419baf3`）结论，本轮未重测。
- **结票结论**：票内范围（原生视图与生命周期护栏 / 触控 SPSC 直传 / `wgpu` 渲染与 WGSL 带体 / Auto 回放 / 首日真实素材 / 三层锁测）全部落地并真机验收通过；几何部分转 [票 14](./14-官方打歌画面几何标定与判定线基准修正.md)，已同批结票。
