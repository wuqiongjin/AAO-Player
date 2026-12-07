# AAO Player（AAO 模拟器）

配套 [AAO Editor](https://github.com/wuqiongjin/AAO-Editor) 的移动端（手机与平板）音游游玩模拟器，面向 BanG Dream / Bestdori 自制谱与 AAO 扩展谱面生态。

## 产品定位

- **无广告、纯粹打歌体验**：面向 Android（APK）与 iOS（未签名 IPA）双端，手机与 iPad / 安卓平板一等适配。
- **发布包零内置版权素材**：版权素材不进仓库、不进发布安装包；皮肤、场地、背景、判定字与键音一律通过用户配置的**资源来源**（`manifest.json` 网址或本地 `.zip`）加载与切换，安装包只自带一套零版权原创默认包作缺件兜底。开发与验收一律以真实素材为基准，仅用于本地构建与真机验证，不随仓库或发布包分发。
- **原生低延迟手感**：采用 **React Native（Expo Prebuild）UI 壳 + Rust 跨端打歌核（`wgpu` 渲染 + `Oboe`/`CoreAudio` 低延迟音频 + 原生多点触控）**，打歌热路径零 JS、零 GC。
- **AAO 生态联动**：支持 Bestdori 官方/社区谱在线浏览与本地离线缓存、AAO Editor **局域网测谱**热推、以及未来「复合滑尾方向键」「视觉流速轴变速与 `0.0` 真时停」等 AAO 扩展规则。

## 开发环境

- **CNB 云原生开发（主构建环境）**：镜像定义在 `.ide/Dockerfile`，`.ide/**` 变更时自动重建；打开环境后自动跑一次环境自检与依赖安装。镜像必须经 `scripts/build/build-dev-image.sh` 构建（它把 `versions.env` 以 `--build-arg` 注入），直接 `docker build .ide` 会因缺少版本参数而失败。
- **Windows**：`powershell -ExecutionPolicy Bypass -File .\scripts\bootstrap.ps1` 自检，`-Fix` 补齐 JDK 17 / Node 24 / Rust / Android SDK；只在云端出包时只需 `adb` 做真机验收。
- **Linux/macOS**：`bash scripts/bootstrap.sh --check`；`--fix` 安装 Rust 与 cargo-ndk，JDK 与 Android cmdline-tools 需自行安装。
- **版本基线**：唯一来源为仓库根 `versions.env`（Node 主版本见 `.nvmrc`、Rust targets 见 `rust-toolchain.toml`）；当前为 Node 24 LTS（下限 24.3.0）/ JDK 17 / Expo SDK 58（RN 0.88）/ compileSdk 37 / build-tools 37.0.0 / NDK 27.1.12297006 / CMake 3.22.1。`scripts/bootstrap.{sh,ps1}`、`.ide/Dockerfile`（经 `scripts/build/build-dev-image.sh`）、`.cnb.yml` 与 GitHub Actions 均从这里读取，不再写死字面量。
- **出包通道**：CNB `dev` push 只跑 Rust/JS 基础测试，通过后自动把源码单向同步到 GitHub，不构建任何产品包；CNB `main` push 仍跑完整测试与 Android Debug 构建，PR 同样做完整门禁，正式 Release 不在 CNB 构建。`main` 分支页可通过 `.cnb/web_trigger.yml` 的按钮手动触发 Debug 构建，或输入版本号把 GitHub Release 资产同步到 CNB Release。同步令牌由 CNB 密钥仓库经 `imports` 注入，具体仓库路径与授权配置见 `.cnb.yml` 及密钥仓库本身，不在文档中展开。
- **GitHub 镜像仓**：`dev` push 跑 iOS 未签名 IPA（artifact 保留 14 天），提供 iOS 侧回归反馈；Android 不在 dev 自动构建，可在 Actions 页对 `dev` 分支手动触发 `workflow_dispatch`（默认 Debug 校验，勾选 `build_release` 产出 Release artifact，均保留 14 天）。`main` push 跑 Android Debug 校验和 iOS 未签名 IPA；`v*` tag push 时 Android Release APK 和 iOS IPA 作为 GitHub Release 资产发布，不占 Actions artifact 500 MB 配额。镜像仓为公开仓库，GitHub-hosted runner 分钟数不限量。

## 文档与任务导航

- 领域术语表：[CONTEXT.md](./CONTEXT.md)
- 架构决策记录：[docs/adr/0001-架构选型与生态边界.md](./docs/adr/0001-架构选型与生态边界.md)
- 技术蓝图与 AAO Editor 复用清单：[docs/research/aao-editor-reuse-and-architecture.md](./docs/research/aao-editor-reuse-and-architecture.md)
- V1 路线与任务拆解：[.scratch/basic-player/map.md](./.scratch/basic-player/map.md)
- Agent 协作约定：[AGENTS.md](./AGENTS.md)
