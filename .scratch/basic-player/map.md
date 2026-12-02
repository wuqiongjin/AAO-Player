# AAO Player V1 Map（决策与任务索引）

> 按 `docs/agents/issue-tracker.md` 约定：本文件仅做决策与任务索引（一行指针 + 结论/状态），细节与过程记录一律写在各自票正文。

## Decisions-so-far

- **架构与生态边界**（2026-11-26 定案，2026-11-27 修订）：详见 [ADR-0001](../../docs/adr/0001-架构选型与生态边界.md) —— React Native（Expo Prebuild）UI 壳 + Rust 跨端打歌核（`wgpu` + `Oboe`/`CoreAudio` + 原生触控）；Android APK + iOS 未签名 IPA；全应用锁定横屏 + 手机/平板一等适配；零内置版权包 + 6 类外部资源源；谱面编译管线 + 解耦视觉流速轴 +「AAO 规则 / Bestdori 社区规则」双规则集切换。
- **出包通道**（2026-12-01 定案·用户，2026-12-02 修订·用户）：`cnb.cool` 主仓承载 Android 与测试流水线（Debug/Release APK 上传 commit 附件），GitHub 镜像仓跑 macOS 未签名 IPA。2026-12-02 用户拍板追加 GitHub Android 兜底：`android-apk.yml` push 跑测试 + Debug APK、手动触发可追加 Release APK。CNB 仍为日常主通道。iOS 未签名 IPA workflow 不变。
- **GitHub Android 产物策略**（2026-12-02 定案·用户）：因 GitHub Free 制品存储仅 500MB（账户级共享），push 的 Debug job 只做构建+签名校验、**不上传 artifact**；仅手动触发的 Release job 上传 artifact（14 天），作为 CNB 不可用时的可安装兜底包。日常 Debug/Release 出包仍走 CNB commit 附件。此条收窄了上条 2026-12-01 决策中"产物上传 artifacts"的范围，经用户确认。
- **CNB → GitHub 源码同步**（2026-12-02 定案·用户）：CNB main push 自动 + `web_trigger_sync_github` 手动，单向同步 main 与 tags 到 GitHub 镜像仓；令牌来自 CNB 密钥仓库（经 `imports` 注入，授权配置在密钥仓库侧完成）。配置细节见 `.cnb.yml` 与 `scripts/sync-to-github.sh`，不在此展开。
- **开发环境**（2026-12-01 本轮实现口径·待验收）：采用 CNB 云原生开发的预构建镜像（`.ide/Dockerfile`）+ `copy-on-write` 缓存卷 + 幂等引导脚本，不采用纯 `setup.sh`。**尚未经用户拍板**，CNB 镜像重建与二次启动缓存命中未实跑。详见 [票 01 Comments](./issues/01-工程骨架与双端构建基线.md)。
- **构建基线落地口径**（2026-12-02 实现·待验收，非定案）：纯 CNG（`/android`、`/ios` 与编译产物 gitignore，自定义原生代码收拢在 `modules/` 与 `plugins/`）；Rust Workspace 5 member + `aao-engine` 统一 FFI（JNI + C ABI）；CNB 两条 APK 流水线通过 `gradle-mirrors.init.gradle`（Maven Central → 腾讯云、`plugins.gradle.org` → 阿里云）绕开共享出口 IP 429。本地已实测 Debug/Release APK 构建与签名，真机安装 / iOS IPA 实跑 / 镜像重建仍未验收，详见 [票 01 实现记录](./issues/01-工程骨架与双端构建基线.md)。

## 里程碑与票清单

### M0 — 垂直切片与工程地基
- `claimed` [01-工程骨架与双端构建基线](./issues/01-工程骨架与双端构建基线.md) (`chore`) — Expo Prebuild + Rust Workspace + CNB 云原生开发环境/构建缓存 + Android APK / iOS 未签名 IPA 构建基线。
- `open` [02-谱面解析与编译管线](./issues/02-谱面解析与编译管线.md) (`feature`, blocked by `01`) — `aao-chart`：Bestdori JSON 解析、非单调滑条规范化、`BpmTimeline`、解耦 `TimeScaleTimeline`、滑条尾方向键融合 pass。
- `open` [03-低延迟音频引擎与主时钟](./issues/03-低延迟音频引擎与主时钟.md) (`feature`, blocked by `01`) — `aao-audio`：Android Oboe + iOS CoreAudio 低延迟输出、BGM 解码、键音同刻归并/响度归一混音与音频主时钟。
- `open` [04-wgpu渲染管线与原生触控视图](./issues/04-wgpu渲染管线与原生触控视图.md) (`feature`, blocked by `01, 02, 03`) — `aao-render` + Expo Native Module：`SurfaceView`/`MTKView` 120Hz `wgpu` 渲染、WGSL 滑条带体、原生多点触控直传与手机/平板自适应投影。

### M1 — 核心判定、校准、练习与本地成绩
- `open` [05-核心判定引擎与极端谱面边界](./issues/05-核心判定引擎与极端谱面边界.md) (`feature`, blocked by `02, 04`) — `aao-judge`：对齐邦邦/Sonolus 判定窗口、轨道区域占领滑条（含 SP 绿条）、Directional/Flick、倒流/越界轨/负 beat 口径。
- `open` [06-延迟校准与打歌偏好设置](./issues/06-延迟校准与打歌偏好设置.md) (`feature`, blocked by `03, 04, 05`) — 听拍自动/手动偏移校准、独立键音开关/音量、流速/音符大小/轨宽/判定线纵移/镜像、基础练习模式（倍速/指定起播/无敌）。
- `open` [07-原创默认资源包与本地成绩存档](./issues/07-原创默认资源包与本地成绩存档.md) (`feature`, blocked by `04, 05`) — 零版权原创默认皮肤/判定字/基础键音 + 本地成绩数据库、结算页与 FAST/SLOW 统计。

### M2 — 资源源与 Bestdori 曲库
- `open` [08-外部资源源协议与皮肤包管理](./issues/08-外部资源源协议与皮肤包管理.md) (`feature`, blocked by `04, 07`) — 6 类 `manifest.json` 网址拉取、SHA-256 校验、本地 `.zip` 导入、分类切换与缺件兜底。
- `open` [09-Bestdori曲库接入与离线缓存曲库](./issues/09-Bestdori曲库接入与离线缓存曲库.md) (`feature`, blocked by `01, 07`) — 复用 AAO Editor 协议层（原生 fetch 无 CORS），官方谱/社区谱搜索试玩 + 离线缓存曲库、收藏夹、缓存管理与横屏双栏 UI。

### M3 — 跨端生态联动
- `open` [10-局域网测谱客户端联调](./issues/10-局域网测谱客户端联调.md) (`feature`, blocked by `06, 07`) — mDNS 发现 + 扫码配对、HTTP/WS 接收 AAO Editor 推送（音频 SHA-256 去重缓存 + 标记点起播）。
- `open` [11-DeepLink与本地谱面交换包入口](./issues/11-DeepLink与本地谱面交换包入口.md) (`feature`, blocked by `02, 09`) — `aaoplayer://` URL Scheme 与 `.aaopkg` 本地包导入，预埋移动端编辑器联动通道。

### 并行预研（无前置阻塞）
- `open` [12-Bestdori自定义字段保真与扩展规则实测](./issues/12-Bestdori自定义字段保真与扩展规则实测.md) (`research`) — 实测 Bestdori `POST /api/post` 对各音符自定义字段的保真/拦截边界，沉淀「滑条尾方向键」与「BPM 扩展字段变速/时停」编码规范。

## Fog（待后续实测或立项时展开的未知点）

- 安卓主流国产机型在 Oboe `PerformanceMode::LowLatency` + `SharingMode::Exclusive` 下的实测往返延迟与蓝牙切换重连行为（票 03 实测）。
- iOS 未签名 IPA 的 GitHub Actions macOS 无证书打包命令（`xcodebuild CODE_SIGNING_ALLOWED=NO`）与常见侧载工具（AltStore / SideStore / TrollStore）兼容性（票 01 实测）。
- Bestdori 服务端对 `BPM` / `Single` / `Slide` 上额外自定义字段（字符串/数字/嵌套对象）的精确白名单或保留行为（票 12 实测）。
- AAO Editor 侧配套能力（本仓外，需在 `bangdream-editor` 另开票）：① 将 `assets-sync` 快照导出为标准 `manifest.json` 资源源的脚本；② 局域网测谱本地服务端与推送 UI。
