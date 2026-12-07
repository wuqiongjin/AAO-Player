# CONTEXT（领域上下文）

> 权威依据仅以下两处：
> - **决策/规则** → `docs/adr/`（ADR，纳入版本控制）。
> - **术语** → 本文件（CONTEXT.md）词汇表。
> 编写代码、issue、测试、方案时使用下文术语，勿漂移到同义词；与 `AAO Editor` 共享的概念保持一致口径。

## 领域

产品定名为 **AAO Player**（中文领域称 **「AAO 模拟器」**，应用标识 `com.aao.player`），是配套 **AAO Editor** 的独立移动端（手机与平板）音游游玩模拟器，面向 BanG Dream / Bestdori 官方谱、社区谱及 AAO 扩展规则谱面生态。

## 产品与生态实体

| 术语 | 英文 | 说明 |
| --- | --- | --- |
| AAO 模拟器 | AAO Player | 本产品本体：独立移动端（Android / iOS，手机与平板）音游游玩软件，与编辑器内只读预览画面「仿真场」严格区隔。_Avoid_: 仿真场、游玩端 |
| 资源来源 | Resource source | 模拟器获取素材包的来源：外部清单网址（`manifest.json`）、本地 `.zip` 导入，以及**仅开发期存在**的内置只读来源（`bundled`）。安装包本体不含版权素材。_Avoid_: 外部快照仓（编辑器 `assets-sync` 私有镜像源）、下载源 |
| 资源包 | Resource pack | 资源来源下发的单类素材单元：一个目录 + `pack.json` 描述文件 + 二进制素材。按 6 个 pack 装载单元组织：`note-skin` / `directional-flick` / `fieldskin` / `bgskin` / `game-ui` / `keysound`；界面上再组合为音符皮肤、场地、表演背景、判定字、特效与数字、键音六栏。内置 `bundled` 包、下载包、导入 `.zip` 包**共用同一格式与同一加载器**。_Avoid_: 皮肤包（只是其中一类）、私有清单格式 |
| 原创默认包 | Built-in default pack | 随安装包自带的一套零版权风险 AAO 原创音符皮肤、舞台背景、判定字与基础键音，与外部资源包同构（同为 `pack.json` 载荷形态），**只作缺件时的逐项兜底，不是开发与验收基准**。_Avoid_: 官方默认皮肤、默认资源 |
| 局域网测谱 | LAN chart testing | 电脑端 AAO Editor 在局域网内向 AAO 模拟器推送当前谱面、哈希去重缓存的音频及可选播放位置/标记点，实现改谱后快速真机试玩的联动能力。_Avoid_: 发布、实时同步编辑 |
| 本地交换包 | Local chart package | 扩展名 `.aaopkg` 的标准 ZIP 谱面打包文件（含 `meta.json`、`chart.json` 与可选音频/封面），供离线分享与未来移动端 AAO Editor 一键拉起试玩。_Avoid_: 工程文件（那是编辑器内部存储结构） |

## 谱面、时间轴与扩展规则

| 术语 | 英文 | 说明 |
| --- | --- | --- |
| 谱面代码 | Chart code | Bestdori 风格 JSON 数组（顶层白名单 `Single` / `Directional` / `Slide` / `Long` / `BPM` 及可选 opaque `System`）；是模拟器的原始输入源。 |
| 拍-秒轴 | BPM timeline | 作者轴（`beat`）经 `BPM` 事件带符号累加换算为播放时钟秒（`realSeconds`）的映射；与 AAO Editor 保持同口径。 |
| 时间原点 | Time origin | 首条生效 `BPM`（最小 `beat`；同拍取数组序最后一条）所在处，`t(首条) = 0`；之前的拍按首条斜率外推为负秒。不要求 `beat = 0` 必有 `BPM`（对齐 AAO Editor ADR-0010 / ADR-0014）。 |
| 倒流区 | Backflow region | 从 `bpm < 0` 到下一条 `bpm > 0` 的作者轴区间；打歌时播放时钟单调递增，音符按折返轨迹运动并在真实到达秒位正常可判。_Avoid_: 倒流段、负 BPM 段 |
| 首条 BPM 之前的击打物 | Pre-origin hittable | **时间 `< 0`**（首条生效 `BPM` 之前）的可击打音符或滑条非 `hidden` 结点：开局即已过线，不渲染、不键音、不扣血、不判 MISS，且不计入可玩音符数与满分分母（开局 combo 从 0 开始；编译产物另记跳过数供诊断）。负拍但时间 `>= 0` 属正常音符。_Avoid_: 负 beat 击打物、以 beat 0 当边界 |
| 越界轨 | Out-of-range lane | `lane < 0` 或 `lane > 6` 的有限数值音符；打歌时触控判定区向外延伸至屏幕左右边缘，确保贴边可击打而不锁死 FC/AP。 |
| SP 绿条 | SP slide | 含至少一个 `hidden` 过渡结点的滑条（按掐首尾 `hidden` 前的源 `connections` 整条传染）；隐藏点只决定带体采样几何、不渲染图标、不计 combo，按当前时刻带体插值轨位连续判定。 |
| 谱面编译管线 | Chart compile pass | 加载谱面代码时，将原始 Bestdori JSON 编译为引擎内部只读可判定实体表与时间轴的预处理阶段；负责校验闸门、规范化非单调滑条、预派生镜像/同时点击线/带体索引/键音表，并保留未知自定义字段与扩展规则接缝。_Avoid_: 谱面清洗（上传 Bestdori 前剥离 `System`/`charge`） |
| 视觉流速轴 | Time-scale timeline | 与拍-秒轴解耦的视觉下落速度倍率曲线（`realSeconds → visualDistance`），支持未来作者控制的变速与 `0.0` 真时停；标准 Bestdori 谱面默认恒定 `1.0×`（与谱面代码无关），不因普通 BPM 变化而改流速。_Avoid_: 直接用普通 BPM 变化当视觉变速、用 `bpm = 0` 表达时停 |
| 复合滑尾方向键 | Slide-tail directional | 规划中的「AAO 规则」扩展复合判定：按住绿条至尾部直接顺势按方向划出，无需抬手重按。具体谱面代码编码形态（滑条尾结点自定义字段 vs 独立方向键融合）待 Bestdori 自定义字段保真实测后再定案，不提前锁死。 |
| 规则集 | Rule profile | 模拟器解析与判定谱面时采用的两档模式：**AAO 规则**（默认，启用滑尾方向键融合与扩展字段变速/时停等 AAO 生态玩法）与 **Bestdori 社区规则**（严格原版兼容口径，关闭扩展规则解释）。_Avoid_: 把「规则集」与「练习模式」或「判定严宽」混称 |

## 打歌、判定与曲库

| 术语 | 英文 | 说明 |
| --- | --- | --- |
| 轨道区域占领 | Lane-zone occupancy | 滑条追踪的邦邦标准判定口径：只校验当前时刻带体所在轨道及左右容错范围内是否有任意手指按住，允许换指与多指接力，不强制锁定单根手指 ID。 |
| 音频偏移校准 | Audio offset calibration | 补偿设备 DAC / 蓝牙耳机输出延迟与玩家听觉习惯的偏移配置（支持听拍自动测算与手动 ms 微调），配合独立打歌键音开关/音量使用。 |
| 离线曲库 | Offline chart library | 玩家从 Bestdori 拉取或本地导入后持久化缓存在设备本机的曲目与谱面集合，支持无网直接游玩、本地收藏与可调缓存上限清理。 |
| 练习模式 | Practice mode | 用于针对性练谱的游玩模式：支持调节倍速、从指定时间点起播、以及锁血/无敌开关；练习成绩与常规正式成绩区分标记。 |
| 社区平台 | Community platform | 外部谱面与曲库承载站点（当前为 Bestdori），区分「官方谱」（官方曲库自带，只有歌手无谱师）与「社区谱」（社区帖载体，带谱师）。 |
