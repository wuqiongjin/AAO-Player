# AGENTS.md

This file configures how agents should work in this repository (`AAO Player`).

## Agent skills & workflows

### Issue tracker

Issues and feature specs live as local markdown files under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Domain docs

Single-context layout — `CONTEXT.md` + `docs/adr/` + `docs/research/` at the repo root. See `docs/agents/domain.md`.
与配套仓库 `AAO Editor`（`../bangdream-editor`）共享跨生态术语与联动边界；修改跨端契约（局域网测谱、资源源清单、谱面扩展字段）时须与上游 ADR 保持对齐。

## 工程红线

1. **打歌热路径零 JS、零 GC**：触控事件采集、判定状态机、音频时钟/混音与 120Hz `wgpu` 渲染必须完整驻留在 `engine/`（Rust 核心），严禁把逐帧逻辑或实时触控回调放回 React Native JS 线程。
2. **安装包零内置版权素材**：严禁将官方 BanG Dream 图集、场地、背景或键音提交进 git 或打入发布安装包；仓内只允许存在 AAO 原创默认包（`assets-default/`），外部版权素材一律通过运行时「资源源」或本地 `.zip` 导入加载。
3. **兼容存量 Bestdori 谱面与规则切换**：默认采用「AAO 规则」（支持滑条尾方向键、自定义扩展字段变速/时停等 AAO 生态玩法），并必须内置切换为「Bestdori 社区规则」的开关（关闭所有扩展解释）；不带扩展标记的常规官方/社区谱在两套规则下须保持 100% 一致的原版恒速与判定口径。
4. **手机与平板一等公民（全 App 横屏）**：全应用锁定横屏（支持左右 180° 自动翻转），任何 UI 页面与打歌几何改动必须同时兼顾 20:9 全面屏手机与 4:3 / 3:2 平板（iPad / 安卓平板）。
