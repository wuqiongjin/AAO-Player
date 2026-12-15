# AAO Player V1 Spec — 最小可用闭环

- **依据**：[ADR-0001](../../docs/adr/0001-架构选型与生态边界.md)、[ADR-0002](../../docs/adr/0002-核心判定规则与预设体系.md)、[CONTEXT.md](../../CONTEXT.md)、[技术蓝图](../../docs/research/aao-editor-reuse-and-architecture.md)
- **目标**：交付可替代 Sonolus 日常游玩 BanG Dream 官方谱 / Bestdori 社区谱、且可与 AAO Editor 局域网联调的移动端（Android APK + iOS 未签名 IPA，含手机与平板）V1 完整闭环。

## 里程碑切分

- **M0 — 垂直切片与工程地基**：先打穿风险最高的 Expo Prebuild + Rust `wgpu` + Oboe/CoreAudio + 原生多点触控链路，实现真机 120Hz 加载本地 JSON 谱面并可敲击出声。
- **M1 — 完整邦邦判定、校准、练习与本地成绩**：对齐官方 Garupa 5 档判定规则与三档预设、处理倒流区/越界轨/首条 BPM 之前（`time < 0`）、支持「AAO 规则 / Bestdori 社区规则」切换、补全偏移校准与蓝牙键音开关、基础练习模式、原创默认资源包与本地成绩存档。
- **M2 — 资源来源与 Bestdori 离线曲库**：外部 6 个 pack 装载单元的资源来源 `manifest.json` / `.zip` 导入管理 + Bestdori 官方谱/社区谱浏览与本地离线缓存曲库（全应用横屏，手机 + 平板响应式）。
- **M3 — 跨端生态联动**：AAO Editor 局域网热推测谱（mDNS/扫码 + 音频哈希缓存 + 标记点起播）+ `aaoplayer://` Deep Link 与 `.aaopkg` 本地交换包入口。
- **并行预研**：Bestdori `POST /api/post` 对音符自定义字段的保真边界实测，为未来滑条尾方向键与视觉变速/时停扩展规则铺路。

## 明确不做（V1 边界）

- 游玩回放录像与成绩分享图（留 V2）
- Bestdori 账号登录、点赞/收藏云同步（留 V2）
- Sonolus `.scp` 皮肤兼容转换器（留 V2）
- 卡组技能、Fever 时段、Live2D 养成演出（长期不做）
- Google Play / App Store / TestFlight 上架（当前仅直装 APK 与未签名 IPA）
