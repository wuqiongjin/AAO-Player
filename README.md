# AAO Player（AAO 模拟器）

配套 [AAO Editor](https://github.com/wuqiongjin/AAO-Editor) 的移动端（手机与平板）音游游玩模拟器，面向 BanG Dream / Bestdori 自制谱与 AAO 扩展谱面生态。

## 产品定位

- **无广告、纯粹打歌体验**：面向 Android（APK）与 iOS（未签名 IPA）双端，手机与 iPad / 安卓平板一等适配。
- **零内置版权素材**：安装包仅含原创默认皮肤与基础键音，通过用户配置的外部**资源源**（`manifest.json` 网址或本地 `.zip`）拉取与切换皮肤、场地、背景与键音。
- **原生低延迟手感**：采用 **React Native（Expo Prebuild）UI 壳 + Rust 跨端打歌核（`wgpu` 渲染 + `Oboe`/`CoreAudio` 低延迟音频 + 原生多点触控）**，打歌热路径零 JS、零 GC。
- **AAO 生态联动**：支持 Bestdori 官方/社区谱在线浏览与本地离线缓存、AAO Editor **局域网测谱**热推、以及未来「滑条尾部方向键」「视觉变速/时停」等 AAO 扩展规则。

## 文档与任务导航

- 领域术语表：[CONTEXT.md](./CONTEXT.md)
- 架构决策记录：[docs/adr/0001-架构选型与生态边界.md](./docs/adr/0001-架构选型与生态边界.md)
- 技术蓝图与 AAO Editor 复用清单：[docs/research/aao-editor-reuse-and-architecture.md](./docs/research/aao-editor-reuse-and-architecture.md)
- V1 路线与任务拆解：[.scratch/basic-player/map.md](./.scratch/basic-player/map.md)
- Agent 协作约定：[AGENTS.md](./AGENTS.md)
