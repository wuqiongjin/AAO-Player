# AAO Editor 复用清单与 AAO Player 技术架构蓝图（2026-11-26）

> 同步自 `bangdream-editor/docs/research/aao-player-architecture-and-reuse.md`；已拍板的决策以 [ADR-0001](../adr/0001-架构选型与生态边界.md) 及 [CONTEXT.md](../../CONTEXT.md) 为准。

---

## 1. 从 AAO Editor（`../bangdream-editor`）可复用的资产与代码

### 1.1 资产层（仅作开发期测试源，严禁直接打包进 AAO Player 发布包）

| 资产类别 | AAO Editor 位置 | 复用方式与缺口 |
| --- | --- | --- |
| 音符与方向键皮肤 | `public/assets/skins/` + `src/rendering/skin/gen/noteSkinRegistry.gen.ts` | 拆为 `note-skin` 与 `directional-flick` 两个 pack 单元导出；直接复用图集切图坐标 |
| 场地与表演背景 | `public/assets/sim/{fieldskin,bgskin}/` + `src/preview/video/sim/gen/simAssetPacks.gen.ts` | 导出为外部资源来源；原创「AAO 舞台」(`public/assets/preview/aao-stage-frame-bg.webp`) 可引入 `assets-default/` 作为内置默认舞台 |
| 特效与数字精灵 | `public/assets/sim/sprites/jp/{combo,digits,particles}.png` | 与判定字/HUD 合并进 `game-ui` pack |
| 判定字与 HUD | `public/assets/game-ui/` | 判定位图已实测 8 个逻辑判定字（7 个文字区域）；与 HUD / 结算图 / 结算音效 / `sim/sprites` 一并归 `game-ui` pack |
| 键音素材包 | `src/assets/audio/keysounds/` | 按 `samples` 导出为外部资源来源；`miss` / `slideHoldLoop` 可选，缺失时回退原创默认包或静默 |

### 1.2 代码与算法层

| 能力域 | AAO Editor 参照模块 | AAO Player 落点 |
| --- | --- | --- |
| Bestdori 社区协议（曲库/社区帖/资产 URL/限流） | `src/community/bestdori/`、`assetUrls.ts`、`transport.ts` | 移植到 `packages/community-bestdori/`，替换 `transport` 为移动端原生 `fetch`（无 CORS 限制） |
| 谱面解析、滑条规范化、倒流与负 beat | `src/chart/editing/ChartConverter.ts`、`SlideSegments.ts`、`src/audio/AudioTiming.ts` | 在 `engine/aao-chart/` 用 Rust 重写，复用相同语义口径与压力测试语料 |
| 场地几何、分段接近公式、带体抗锯齿光栅 | `src/preview/video/sim/simGeometry.ts`、`simBandGpu.ts`、`simHud.ts` | 在 `engine/aao-render/` 用 Rust + `wgpu`（WGSL）重写 |
| 音频回放与触控判定 | Web Audio（不适合移动端低延迟） | 全新建于 `engine/aao-audio/`（Oboe/CoreAudio）与 `engine/aao-judge/` |

---

## 2. 分层架构图

```mermaid
flowchart TB
  subgraph RN["React Native UI 壳 (Expo Prebuild · TypeScript)"]
    UI["选曲 / Bestdori 社区 / 离线曲库 / 设置 / 结算 / 平板双栏布局"]
    NET["packages/community-bestdori (原生 fetch transport)"]
    RES["资源来源管理器 (manifest.json / zip 校验与缓存)"]
    LAN["局域网测谱客户端 (mDNS + QR + HTTP/WS)"]
    LINK["Deep Link (aaoplayer://) & .aaopkg 导入"]
  end

  subgraph BRIDGE["Expo Native Module (modules/aao-engine-bridge · Kotlin/Swift)"]
    VIEW["全屏打歌视图 (Android SurfaceView / iOS MTKView)"]
    TOUCH["原生多点触控事件直传 (含 Historical MotionEvent 时间戳)"]
    CMD["生命周期与控制桥 (LoadChart / Start / Pause / Seek / OnResult)"]
  end

  subgraph RUST["Rust 跨端打歌核 (engine/ · 零 GC)"]
    CHART["aao-chart: 编译管线 + BpmTimeline + 解耦 TimeScaleTimeline"]
    JUDGE["aao-judge: 判定状态机 + 轨道区域占领 (复合滑尾方向键待票 12)"]
    AUDIO["aao-audio: Android Oboe / iOS CoreAudio 音频主时钟与混音"]
    RENDER["aao-render: wgpu 120Hz 渲染 + WGSL 带体 + 手机/平板自适应投影"]
  end

  RN --> CMD
  VIEW --> RENDER
  TOUCH --> JUDGE
  CMD --> CHART
  CHART --> JUDGE
  CHART --> RENDER
  JUDGE --> AUDIO
  JUDGE --> RENDER
  AUDIO --> RENDER
  AUDIO --> JUDGE
  JUDGE -. 成绩与 FAST/SLOW 统计 .-> CMD
```

---

## 3. 跨端协议速查

### 3.1 资源来源清单（`manifest.json`）

```json
{
  "schemaVersion": 1,
  "id": "example-resource-source",
  "name": "Example Resource Source",
  "updatedAt": "2026-11-26T00:00:00Z",
  "packs": {
    "noteSkins": [
      {
        "id": "skin00",
        "name": "Skin 00",
        "url": "skins/skin00.zip",
        "sha256": "...",
        "bytes": 128000,
        "directionalFlick": "directionalflickskin00"
      }
    ],
    "directionalFlicks": [
      { "id": "directionalflickskin00", "name": "Directional Skin 00", "url": "skins/directionalflickskin00.zip", "sha256": "...", "bytes": 64000 }
    ],
    "fieldSkins": [],
    "backgrounds": [],
    "gameUi": [
      { "id": "default", "name": "Default Game UI", "url": "game-ui/default.zip", "sha256": "...", "bytes": 848000 }
    ],
    "keySounds": []
  }
}
```

清单按 6 个 **pack 装载单元**组织；展示层再组合为音符皮肤（`note-skin` + `directional-flick`）、场地、表演背景、判定字与特效数字（同一个 `game-ui` 包的两栏）、键音。激活键使用 `sourceId + category + id`，entry 可带 `version` / `updatedAt`。

### 3.2 局域网测谱（AAO Editor → AAO Player）
- mDNS 服务类型：`_aao-test._tcp.local.`；二维码 URI：`aaoplayer://lan?host=<ip>&port=<port>&token=<token>`。
- 推送载荷：`{ projectId, chartId, chartJson, audioSha256, audioUrl, coverSha256, coverUrl, startSeconds?, playbackRate?, invincible? }`。
- 音频按 `audioSha256` 命中本地缓存即跳过下载；WebSocket 预留上行回传通道供 V2 调试闭环使用。

### 3.3 本地交换包（`.aaopkg`）与 Deep Link
- URL Scheme：`aaoplayer://play?package=<uri>&start=<sec>&returnUrl=<scheme>`、`aaoplayer://lan?...`、`aaoplayer://source?url=<manifestUrl>`。
- `.aaopkg`（ZIP）：`meta.json` + `chart.json` + 可选 `audio.*` + 可选 `cover.*`。

---

## 4. 目标目录规划（写代码阶段按此落位）

```text
AAO-Player/
├── .github/workflows/          # 仅 macOS 无证书未签名 IPA（Android APK 在 CNB 主仓，2026-12-01 定案）
├── CONTEXT.md
├── AGENTS.md
├── docs/
│   ├── adr/
│   ├── agents/
│   └── research/
├── .scratch/basic-player/
├── app/                        # Expo Router UI 壳（全应用横屏，手机 + 平板双栏）
├── src/                        # 应用层共享 TS 模块（布局断点、状态、业务封装等）
├── plugins/                    # Expo Config Plugins（CNG 原生配置注入）
├── packages/
│   └── community-bestdori/     # 复用自 AAO Editor 的 Bestdori 协议层
├── modules/
│   └── aao-engine-bridge/      # Expo Native Module (Kotlin + Swift + C ABI)
├── engine/                     # Rust Workspace
│   ├── aao-engine/             # 统一 FFI 门面（JNI + C ABI）
│   ├── aao-chart/
│   ├── aao-judge/
│   ├── aao-audio/
│   └── aao-render/
└── assets-default/             # AAO 原创无版权默认包
```
