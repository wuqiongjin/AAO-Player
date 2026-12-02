# AAO Player（AAO 模拟器）

配套 [AAO Editor](https://github.com/wuqiongjin/AAO-Editor) 的移动端（手机与平板）音游游玩模拟器，面向 BanG Dream / Bestdori 自制谱与 AAO 扩展谱面生态。

## 产品定位

- **无广告、纯粹打歌体验**：面向 Android（APK）与 iOS（未签名 IPA）双端，手机与 iPad / 安卓平板一等适配。
- **零内置版权素材**：安装包仅含原创默认皮肤与基础键音，通过用户配置的外部**资源源**（`manifest.json` 网址或本地 `.zip`）拉取与切换皮肤、场地、背景与键音。
- **原生低延迟手感**：采用 **React Native（Expo Prebuild）UI 壳 + Rust 跨端打歌核（`wgpu` 渲染 + `Oboe`/`CoreAudio` 低延迟音频 + 原生多点触控）**，打歌热路径零 JS、零 GC。
- **AAO 生态联动**：支持 Bestdori 官方/社区谱在线浏览与本地离线缓存、AAO Editor **局域网测谱**热推、以及未来「复合滑尾方向键」「视觉流速轴变速与 `0.0` 真时停」等 AAO 扩展规则。

## 开发环境

- **CNB 云原生开发（主构建环境）**：镜像定义在 `.ide/Dockerfile`，`.ide/**` 变更时自动重建；打开环境后自动跑一次环境自检与依赖安装。镜像必须经 `scripts/build-dev-image.sh` 构建（它把 `versions.env` 以 `--build-arg` 注入），直接 `docker build .ide` 会因缺少版本参数而失败。
- **Windows**：`powershell -ExecutionPolicy Bypass -File .\scripts\bootstrap.ps1` 自检，`-Fix` 补齐 JDK 17 / Node 24 / Rust / Android SDK；只在云端出包时只需 `adb` 做真机验收。
- **Linux/macOS**：`bash scripts/bootstrap.sh --check`；`--fix` 安装 Rust 与 cargo-ndk，JDK 与 Android cmdline-tools 需自行安装。
- **版本基线**：唯一来源为仓库根 `versions.env`（Node 主版本见 `.nvmrc`、Rust targets 见 `rust-toolchain.toml`）；当前为 Node 24 LTS（下限 24.3.0）/ JDK 17 / Expo SDK 58（RN 0.88）/ compileSdk 37 / build-tools 37.0.0 / NDK 27.1.12297006 / CMake 3.22.1。`scripts/bootstrap.{sh,ps1}`、`.ide/Dockerfile`（经 `scripts/build-dev-image.sh`）、`.cnb.yml` 与 GitHub Actions 均从这里读取，不再写死字面量。
- **出包通道**：CNB 主仓跑测试 + Android Debug/Release APK（产物上传 commit 附件）。CNB main push 会自动把源码单向同步到 GitHub 镜像仓（也可在 CNB 手动触发 `web_trigger_sync_github`）；同步令牌由 CNB 密钥仓库经 `imports` 注入，具体仓库路径与授权配置见 `.cnb.yml` 及密钥仓库本身，不在文档中展开。
- **GitHub 镜像仓**：跑 iOS 未签名 IPA（macOS）；Android 侧 push 只做构建+签名校验不上传制品，手动触发（`workflow_dispatch`，勾选 `build_release`）才产出 Release APK artifact（14 天）作 CNB 不可用时的兜底。GitHub Free 制品存储仅 500MB（账户级共享），故不重复上传 Debug APK。

## 文档与任务导航

- 领域术语表：[CONTEXT.md](./CONTEXT.md)
- 架构决策记录：[docs/adr/0001-架构选型与生态边界.md](./docs/adr/0001-架构选型与生态边界.md)
- 技术蓝图与 AAO Editor 复用清单：[docs/research/aao-editor-reuse-and-architecture.md](./docs/research/aao-editor-reuse-and-architecture.md)
- V1 路线与任务拆解：[.scratch/basic-player/map.md](./.scratch/basic-player/map.md)
- Agent 协作约定：[AGENTS.md](./AGENTS.md)
