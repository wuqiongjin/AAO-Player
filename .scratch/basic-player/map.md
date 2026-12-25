# AAO Player V1 Map（决策与任务索引）

> 按 `docs/agents/issue-tracker.md` 约定：本文件仅做决策与任务索引（一行指针 + 结论/状态），细节与过程记录一律写在各自票正文。

## Decisions-so-far

- **架构与生态边界**（2026-11-26 定案，2026-11-27 修订）：详见 [ADR-0001](../../docs/adr/0001-架构选型与生态边界.md) —— React Native（Expo Prebuild）UI 壳 + Rust 跨端打歌核（`wgpu` + `Oboe`/`CoreAudio` + 原生触控）；Android APK + iOS 未签名 IPA；全应用锁定横屏 + 手机/平板一等适配；零内置版权包 + 6 类外部资源来源；谱面编译管线 + 解耦视觉流速轴 +「AAO 规则 / Bestdori 社区规则」双规则集切换。
- **构建基线落地口径**（2026-12-02 实现 / 2026-12-06 结票，非定案）：纯 CNG（`/android`、`/ios` 与编译产物 gitignore，自定义原生代码收拢在 `modules/` 与 `plugins/`）；Rust Workspace 5 member + `aao-engine` 统一 FFI（JNI + C ABI）；CNB Debug 流水线与 GitHub Android 构建通过 `gradle-mirrors.init.gradle`（Maven Central → 腾讯云、`plugins.gradle.org` → 阿里云）绕开共享出口 IP 429。本地已实测 Debug/Release APK 构建与签名；Android 真机与 iPad 真机冒烟均通过（iPad 显示 FFI 连通与平板横屏 viewport）。详见 [票 01 实现记录](./issues/01-工程骨架与双端构建基线.md)。
- **开发环境**（2026-12-01 本轮实现口径·待验收）：采用 CNB 云原生开发的预构建镜像（`.ide/Dockerfile`）+ `copy-on-write` 缓存卷 + 幂等引导脚本，不采用纯 `setup.sh`。**尚未经用户拍板**，CNB 镜像重建与二次启动缓存命中未实跑，不纳入 `basic-player` effort 验收。
- **effort 边界**（2026-12-06 定案·用户）：`basic-player` 只覆盖双端构建基线与真机冒烟；release / 发版流水线不在本 effort 内。
- **票 02 谱面解析与编译管线口径**（2026-12-06 定案·用户）：100% 对齐 AAO Editor `ADR-0009`/`0010`/`0014`（首条生效 BPM 为时间原点、`time < 0` 跳过且不计入可玩音符数与开局 combo、同严硬拒绝闸门、双口径键音、编译期镜像与预派生）；「复合滑尾方向键」与扩展变速 JSON 解释移出 M0（待票 12 实测后定案），票 02 仅留 `TimeScaleTimeline` 轻量接缝与 `RuleProfile` 占位。详见 [ADR-0001](../../docs/adr/0001-架构选型与生态边界.md) 与 [票 02](./issues/02-谱面解析与编译管线.md)。
- **开发期真实素材基准**（2026-12-07 定案·用户）：开发与验收一律以真实素材为基准，不再以合成键音 / 占位纹理 / 原创默认包作为验收依据；素材经取件脚本落入 gitignore 目录，仅用于本地构建与真机验证（提交与发布闸门不变）。取件链路复刻上游 `assets-sync`（编码常量兜底 + `ASSETS_SOURCE` 逃生口 + token 候选链 + `--check`），7 条 payload 根；`*.gen.ts` 注册表经 dev 期投影**物化为标准 `pack.json` 资源包**，开发期与运行时共用同一 loader（`bundled` / `zip` / `http` 三种来源）。连带调整：03 重开补真实键音/BGM 链路；04 首日消费真实图集；07 交出 `pack.json` 所有权并降为发布前默认包；新增票 13 承接格式与内置来源；08 只保留网络与 zip 两条来源；12 语料改真实谱。
- **未发布阶段允许内置素材**（2026-12-07 定案·用户）：本地构建可用 `AAO_EMBED_ASSETS=1` 把 `.local-assets` 打进产物（debug / release 均可），仅限自用与团队内测；素材永不进 git；发版前由校验脚本拦截内置产物。
- **票 13 资源包格式对齐**（2026-12-07 定案·用户）：`pack.json` 唯一加载器放 RN/TS 侧（校验/来源/路径解析），Rust 只消费绝对路径与坐标/采样元数据；`game-ui` 包纳入 `sim/sprites/jp/{combo,digits,particles}.png`（27 文件）；`rank-letter` 本轮仅 SS 显式声明；`bundled` 由原生模块递归复制到私有目录。详见 [票 13](./issues/13-资源包格式与内置资源来源.md)。
- **票 08 manifest 与 13 pack 单元对齐**（2026-12-07 定案·用户）：`manifest.json` 按 6 个 pack 装载单元定义（`note-skin` / `directional-flick` / `fieldskin` / `bgskin` / `game-ui` / `keysound`）；音符皮肤 = `note-skin` + `directional-flick`，`game-ui` 单包驱动判定字/特效两栏；激活键 `sourceId + category + id`，pack 带 `version` / `sha256` / `bytes`；本地 `.zip` v1 单包；外部包允许部分包并逐项回退。详见 [票 08](./issues/08-外部资源来源协议与皮肤包管理.md)。
- **票 03 低延迟音频与真实素材收口**（2026-12-08 结票）：Android Oboe / iOS CoreAudio 真实键音包（含 `GREAT`/`GOOD` 与 `HOLD` 回退）、真实 BGM 主时钟与播完暂停、蓝牙重连恢复双端真机复验通过。详见 [票 03](./issues/03-低延迟音频引擎与主时钟.md)。
- **票 04 渲染管线与原生触控视图开工前对齐**（2026-12-08 定案·用户）：平板水平基线 `min(H/750, W/1334)` + 纵深 `0.82H` + 背景全屏 `cover`；票 04 内置 Auto 视觉回放 + 独立多指轨道反馈；Debug 压测谱接入社区谱 `150030`（含音频）+ `bgm001` 官谱；顶栏 HUD 走真实素材 + Rust 轻量内置字形图集；WGSL 带体直画主通道；iOS `UIView`+`CAMetalLayer`+`CADisplayLink` 120Hz（`CADisableMinimumFrameDurationOnPhone`）、Android `vulkan`；双层锁测（无 GPU 含 `naga` 校验 + 有适配器跑离屏）。详见 [票 04](./issues/04-wgpu渲染管线与原生触控视图.md)。**（2026-12-09 修订：其中「纵深 `0.82H`」条款已作废——官方实测平板 `0.758H`、手机 `0.777H`，改由 [票 14](./issues/14-官方打歌画面几何标定与判定线基准修正.md) 的分档口径接管；背景 `cover`、消失点共线与四个可调项仍然有效。）**

- **官方画面几何分档口径**（2026-12-09 定案·用户）：官方手机与平板是两套布局，按 `W/H` 阈值 `1.75` 分档——平板 `0.758H / 11.56%W`、手机 `0.777H / 8.72%W`（provisional）；场地图固定 `1160:610`、play line 读纹理宽高比；纵移改绝对值 `65–90%H`、轨宽乘数收窄 `0.85–1.25`，并留「恢复官方默认」。16:9 手机样本仍在待取件。详见 [票 14](./issues/14-官方打歌画面几何标定与判定线基准修正.md) 与 [实测文档](../../docs/research/official-stage-geometry.md)。

- **票 04 / 14 结票口径**（2026-12-13 定案·用户）：iOS 状态栏 / home indicator 修复与 120 fps 稳定经真机确认；Android ColorOS `VRR [OTI-HW]` 高亮度静置约 3.5 s 降 60 Hz 属固件行为，**接受为已知限制**（下次触控即恢复；判定与音频时钟走 `CLOCK_MONOTONIC`，不受显示降帧影响），不再对抗；几何分档常量经实机复算通过（iPad 11" `0.7577H / 11.54%W`、20:9 手机 `0.7759H / 8.72%W`）。16:9 手机与 3:2 / 16:10 平板的**官方**样本仍未取件，不阻塞。
- **CI 离屏渲染门禁**（2026-12-14 定案·用户）：`.ide/Dockerfile` 内置 lavapipe，CI 的 Rust 测试步骤 `AAO_REQUIRE_GPU=1` 硬失败；7 档离屏快照只锁几何不变量（判定线 / 轨宽 / 场地图 / 分档），**不做 golden hash**。此口径**反转 [票 04](./issues/04-wgpu渲染管线与原生触控视图.md) Q6「暂不内置 `mesa-vulkan-drivers`」**；`.github` 镜像仓同步同门禁。详见 [票 15](./issues/15-CI离屏渲染快照矩阵与lavapipe门禁.md)。
- **票 05 核心判定规则与预设体系**（2026-12-15 定案·用户，**2026-12-16 修订**）：详见 [ADR-0002](../../docs/adr/0002-核心判定规则与预设体系.md) —— 对齐官方 Garupa 5 档（`GOOD` 断连不扣血、`BAD -50`、`MISS -100`、血量归零不中断结算标 `FAIL`）；`舒适（默认）/ 官方 / 严格` 三档预设；单指绑定滑条 + 断触节点续接（区分垂直直条尾 5 档与弯条尾仅 P/M、直条/弯条尾粉键差异；多指占领/无尾判/蹭粉键留扩展接缝）；`±1.175` 轨邻轨宽度 + 默认 `16ms` 邻轨防抢占优化；练习模式倍速按物理 ms、中段跨滑条续接、分数固定 `0000000`（打歌置灰）；`FAST/SLOW` 默认开且可切。**2026-12-16 细化（[票 18](./issues/18-滑条断触带体生命周期与触控视觉及边缘防误返.md)）**：确立滑条完全节点独立不连坐模型（2 点与多点统一，兼顾未来尾方向滑键 / 无尾判 / 尾 Trace 扩展）、带体按逻辑段随前驱/终点 MISS 立刻消失且禁止中段裸接、带体恒定亮度移除遗留常驻触控光斑、打歌页 iOS 禁用右滑返回 + Android 200dp 排除区与返回键自动暂停。
- **打歌 HUD、打击特效与 HOLD 循环音对齐**（2026-12-14 结票）：[票 16](./issues/16-打歌HUD与打击特效及HOLD音效精修.md) 完成 8 项视觉 / HUD / 音频修复与二轮真机反馈回修——判定字 `0.056 * design_h`、COMBO `0.35H`、HUD 缩放与 `StageTier` 同源（`HudLayout`），分数 / 生命条 4-slice 对齐与圆角裁剪，生命值改为绿色 `{life}/1000`，HOLD 循环音 gapless 解码 + 静音裁切 / 互相关锁相 / 等功率 crossfade，打击与长条按住特效 100% 对齐 `AAO-Editor` `07c92a98`；票 15 矩阵已回填顶栏 HUD 断言。

## 里程碑与票清单

### M0 — 垂直切片与工程地基
- `resolved` [01-工程骨架与双端构建基线](./issues/01-工程骨架与双端构建基线.md) (`chore`) — Expo Prebuild + Rust Workspace + CNB 云原生开发环境/构建缓存 + Android APK / iOS 未签名 IPA 构建基线。
- `resolved` [02-谱面解析与编译管线](./issues/02-谱面解析与编译管线.md) (`feature`, blocked by `01`) — `aao-chart`：Bestdori JSON 校验与解析、非单调滑条规范化、`BpmTimeline`、编译期预派生与双口径键音、`TimeScaleTimeline` 轻量接缝。
- `resolved` [03-低延迟音频引擎与主时钟](./issues/03-低延迟音频引擎与主时钟.md) (`feature`, blocked by `01`, `13`) — `aao-audio`：Android Oboe + iOS CoreAudio 低延迟输出、BGM 解码、真实键音包加载与音频主时钟（Android/iOS 双端真实键音与 BGM 复验通过，2026-12-08 结票）。
- `resolved` [13-资源包格式与内置资源来源](./issues/13-资源包格式与内置资源来源.md) (`feature`, blocked by `01`) — `pack.json` v1 规范、dev 期物化脚本产物、`bundled` 只读来源、缺件逐项兜底；产物即票 08 协议的第一个资源包。
- `resolved` [04-wgpu渲染管线与原生触控视图](./issues/04-wgpu渲染管线与原生触控视图.md) (`feature`, blocked by `01, 02, 03, 13`) — `aao-render` + Expo Native Module：`SurfaceView`/`CAMetalLayer` 120Hz `wgpu` 渲染、WGSL 滑条带体、原生多点触控直传与手机/平板自适应投影；首日消费真实皮肤图集与判定位图。2026-12-13 结票：iOS 状态栏 / home indicator 修复与 120 fps 稳定经真机确认（60 fps 根因是 `desired_maximum_frame_latency=1` 双缓冲余量为 0，改三缓冲消除）；ColorOS `VRR [OTI-HW]` 静置降帧接受为已知限制。
- `resolved` [14-官方打歌画面几何标定与判定线基准修正](./issues/14-官方打歌画面几何标定与判定线基准修正.md) (`grilling`, blocked by `04`) — 用官方实测替代 `0.82H`：按 `W/H` 1.75 分档取判定线 `0.758H / 0.777H`、轨宽 `11.56% / 8.72% W`；纵移改绝对值（65–90%）、轨宽乘数收窄（0.85–1.25）；场地图固定比例、play line 读纹理宽高比。2026-12-13 实机复算通过（平板 `0.7577H / 11.54%W`、手机 `0.7759H / 8.72%W`）。

- `resolved` [16-打歌HUD与打击特效及HOLD音效精修](./issues/16-打歌HUD与打击特效及HOLD音效精修.md) (`bug`, blocked by `03, 04, 14, 15`) — 修复真机 8 项问题（AUTO 判定字缩小与同源缩放、COMBO 上移、分数/生命 4-slice 填充对齐与圆角、刻度与字母上下位置、生命值 `1000/1000` 绿色分数形式、HOLD 循环音 gapless + 静音修剪 + crossfade 闭环、100% 对齐 `AAO-Editor` `07c92a98` 打击与长条按住特效），并落实票 15 HUD 同源缩放与矩阵断言回填。2026-12-14 结票。

### M1 — 核心判定、校准、练习与本地成绩
- `open` [05-核心判定引擎与极端谱面边界](./issues/05-核心判定引擎与极端谱面边界.md) (`feature`, blocked by `02, 03, 04`) — `aao-judge`：按 [ADR-0002](../../docs/adr/0002-核心判定规则与预设体系.md) 落地官方 5 档与 3 档判定预设、单指绑定滑条（直/弯条尾判差异 + 节点续接）、邻轨防抢占优化、练习模式/极端谱面边界及 120Hz 渲染/键音闭环。
- `resolved` [17-滑条尾粉键FlickArmed卡死判定线程](./issues/17-滑条尾粉键FlickArmed卡死判定线程.md) (`bug`, blocked by `02, 03, 04`) — 修复未绑定滑条/直条尾粉键在 `Down` 补接进入 `FlickArmed` 后 `check_held_slide_ticks` 与 `advance_slide_cursor` 状态判断冲突导致的 `aao-gameplay` 线程死循环卡死。
- `open` [18-滑条断触带体生命周期与触控视觉及边缘防误返](./issues/18-滑条断触带体生命周期与触控视觉及边缘防误返.md) (`bug`, blocked by `04, 05`) — 移除票 04 遗留常驻青色轨光柱与调试触控圈；滑条按完全节点独立模型（2 点与多点统一不连坐，已同步 [ADR-0002](../../docs/adr/0002-核心判定规则与预设体系.md)）随节点 MISS 立刻隐藏对应逻辑带体段并禁止中段裸接；iOS 禁用打歌页右滑返回、Android 聚焦 200dp 排除区并拦截返回键自动暂停。
- `open` [19-轨道空按与击打反馈特效及空按音效调查](./issues/19-轨道空按与击打反馈特效及空按音效调查.md) (`feature`, blocked by `03, 04, 05, 18`) — 专项调查并对齐官方 BanG Dream! / `sonolus-bandori-engine` 的轨道空按与击打反馈特效（`0.2s` 轨闪、判定线槽位光效）及空击音效与素材包支持。
- `open` [20-切出后台自动暂停与回前台弹窗保护](./issues/20-切出后台自动暂停与回前台弹窗保护.md) (`bug`, blocked by `03, 04`) — 修复 Android 切后台继续播放/判 MISS 与 iOS 切回前台无缝续播问题：双端失焦/切后台原生即时暂停音频并冻结时钟、回前台保持暂停弹窗不自动续播（Auto-Play 一致，严守 ADR-0002 不因暂停判 MISS）。
- `resolved` [21-暂停恢复3-2-1动效倒计时](./issues/21-暂停恢复3-2-1动效倒计时.md) (`feature`, blocked by `20`) — 暂停弹窗点「继续」后的紧凑型 3-2-1 恢复倒计时（约 1.5s–1.8s，带层次动效与中途切后台/失焦回退暂停窗保护）。
- `open` [22-多指按住时暂停点击与滑条暂停恢复续接](./issues/22-多指按住时暂停点击与滑条暂停恢复续接.md) (`bug`, blocked by `04, 05, 20, 21`) — 暂停热区下沉至 Rust `hud_layout.pause_box` 支持多指按住时 `Up` 触发并同步冻结时钟；倒计时改透传浮层支持提前预按，续播瞬间按方案 B1 无缝重绑暂停挂起滑条（未按住则按提前断触判 MISS 防白嫖，已同步 [ADR-0002](../../docs/adr/0002-核心判定规则与预设体系.md)）。
- `open` [23-多指同时拍打音效音量骤降](./issues/23-多指同时拍打音效音量骤降.md) (`bug`, blocked by `03, 05, 19`) — 方案 A 已落地（单一 `AudioMixer` 归一化 + 空槽/静音过滤 + `KeySoundId` 去重 + 固定锚点 3ms 窗 + 排除倒计时音），全量 Rust 测试与真实 `skin00` 波形复测通过；待双端真机验收结票。
- `open` [06-延迟校准与打歌偏好设置](./issues/06-延迟校准与打歌偏好设置.md) (`feature`, blocked by `03, 04, 05`) — 听拍自动/手动偏移校准、独立键音开关/音量、流速/音符大小/轨宽/判定线纵移/镜像、基础练习模式（倍速/指定起播/无敌）。
- `open` [07-原创默认资源包与本地成绩存档](./issues/07-原创默认资源包与本地成绩存档.md) (`feature`, blocked by `04, 05, 13`) — 本地成绩数据库、结算页与 FAST/SLOW 统计；原创默认包降为**发布前 backlog**（`pack.json` 布局已移交票 13），不再阻塞里程碑。

### M2 — 资源来源与 Bestdori 曲库
- `open` [08-外部资源来源协议与皮肤包管理](./issues/08-外部资源来源协议与皮肤包管理.md) (`feature`, blocked by `04, 13`) — 按 6 个 pack 单元定义的 `manifest.json` 网址拉取、SHA-256 校验、本地 `.zip` 导入、分类激活与缺件兜底；内置只读来源薄片已由票 13 先行落地，本票只补网络与导入两条来源。
- `open` [09-Bestdori曲库接入与离线缓存曲库](./issues/09-Bestdori曲库接入与离线缓存曲库.md) (`feature`, blocked by `01, 07`) — 复用 AAO Editor 协议层（原生 fetch 无 CORS），官方谱/社区谱搜索试玩 + 离线缓存曲库（统一 SHA-256 `BlobStore`）、收藏夹、缓存管理与横屏双栏 UI。

### M3 — 跨端生态联动
- `open` [10-局域网测谱客户端联调](./issues/10-局域网测谱客户端联调.md) (`feature`, blocked by `06, 07, 09`) — mDNS 发现 + 扫码配对、HTTP/WS 接收 AAO Editor 推送（复用 `BlobStore` 音频去重缓存 + 标记点起播）。
- `open` [11-DeepLink与本地谱面交换包入口](./issues/11-DeepLink与本地谱面交换包入口.md) (`feature`, blocked by `02, 08, 09, 10`) — `aaoplayer://` URL Scheme 与 `.aaopkg` 本地包导入，预埋移动端编辑器联动通道。

### 工程护栏（不入里程碑）
- `resolved` [15-CI离屏渲染快照矩阵与lavapipe门禁](./issues/15-CI离屏渲染快照矩阵与lavapipe门禁.md) (`chore`, 无阻塞) — `mesa-vulkan-drivers` 下按 7 种屏幕比例离屏出图并存 CI 附件，用像素探针锁判定线行 / 轨宽 / 场地图共线；同时把「无适配器即 skip」的假门禁改成硬失败。阶段 1 落地并经用户验收（几何门禁 + 兜底/真实素材两套快照）。

### 并行预研（无前置阻塞）
- `open` [12-Bestdori自定义字段保真与扩展规则实测](./issues/12-Bestdori自定义字段保真与扩展规则实测.md) (`research`) — 实测 Bestdori `POST /api/post` 对各音符自定义字段的保真/拦截边界，沉淀「滑条尾方向键」与「BPM 扩展字段变速/时停」编码规范。

## Fog（待后续实测或立项时展开的未知点）

- 安卓主流国产机型在 Oboe `PerformanceMode::LowLatency` + `SharingMode::Exclusive` 下的实测往返延迟与蓝牙切换重连行为（票 03 实测）。
- Bestdori 服务端对 `BPM` / `Single` / `Slide` 上额外自定义字段（字符串/数字/嵌套对象）的精确白名单或保留行为（票 12 实测）。
- AAO Editor 侧配套能力（本仓外，需在 `bangdream-editor` 另开票）：① 让构建产物额外直出标准 `pack.json` / `manifest.json`（本仓 dev 期投影已先行自产，待上游直出后换源即可）；② 局域网测谱本地服务端与推送 UI。
- **专门的谱面压力测试（未来独立开票）**：覆盖极端自制谱（越界轨、高密 SP 弯条、倒流折返、负秒音符等）的渲染/判定/音频联合压测；其中「CI 内置 `mesa-vulkan-drivers`（lavapipe）做软件离屏像素回归」已独立立项为 [票 15](./issues/15-CI离屏渲染快照矩阵与lavapipe门禁.md)。
- **打歌 HUD 与布局精修（已立项为 [票 16](./issues/16-打歌HUD与打击特效及HOLD音效精修.md)）**：范围限定为「布局与可读性骨架」——顶栏排布、安全区避让、暂停面板、调试角标开关、判定线与轨道的可调项入口；**不碰**依赖票 05 判定核的反馈语义（判定字内容、`FAST / SLOW`、combo 动效、结算联动）。**已由 [票 16](./issues/16-打歌HUD与打击特效及HOLD音效精修.md) 定案实现**：HUD 缩放已改为与 `StageTier` 同源（`HudLayout::hud_scale`，平板档恒占可用宽 `~34.0%`、手机档恒占 `~25.65%`），并已按 [票 15](./issues/15-CI离屏渲染快照矩阵与lavapipe门禁.md) §5 回填 `snapshot_matrix.rs` 顶栏安全区 / 不重叠 / 档内占屏比 / 生命条像素断言（2026-12-14 已结票）。
- **App 外壳信息架构与视觉体系（未开票，计划在票 07 或 09 开工前，以先到者为准）**：导航结构、横屏手机/平板分栏规则、主题与字阶、空态 / 加载 / 错误态。等结算与曲库等核心功能面成形后再做，避免反复返工。
