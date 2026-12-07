# Bestdori 音频资源格式与真实素材实测（2026-12-07）

> 服务票 03（音频引擎真实素材验收）与票 09（曲库接入）。只记录跨票可复用的事实与取件口径；
> 单次验收结果与真机数据仍写在对应票的 `## Comments`。

## 1. 曲目 BGM

- 官方 BGM 资源 URL 模式：
  `https://bestdori.com/assets/{server}/sound/{bgmId}_rip/{bgmId}.mp3`
  - `server`：`jp` / `en` / `tw` / `cn` / `kr`；
  - `bgmId` 形如 `bgm001`。
- 2026-12-07 实测 `bgm001_rip/bgm001.mp3`：HTTP 200、`content-type: audio/mpeg`、约 3.98 MB。
- 直接解析 MP3 帧头：**48 kHz**；`jp/en/tw/cn/kr` 五服返回的同一曲目均为 48 kHz，未发现 44.1 kHz 官方 BGM。
- 因此票 03 票面“44.1 kHz → 48 kHz 输出”的 BGM 假设不成立；该重采样路径改由真实键音素材覆盖（见下）。

## 2. 键音包采样率

真实 bundled 键音包（`keysound/skin00` 等）内实测：

| 文件 | 采样率 |
| --- | --- |
| `perfect.mp3`（tap/slide 共用） | 44.1 kHz |
| `flick.mp3` | 44.1 kHz |
| `shared/SE_RHYTHM_TAP_SKILL.mp3` | 48 kHz |
| `shared/directional_fl*.mp3` | 48 kHz |

- `miss` / `slideHoldLoop` 为可选采样；`sound/common/miss.mp3` 存在但为数字静音，tapseskin 每包内不含 `miss`，缺失时按票 13 口径回退或静默。
- 2026-12-08 复核：上游 AAO-Editor `KeySoundKind` 仅 `tap | flick | skill | slide | directional`；素材镜像 `AAO-Editor-Assets-Mirror` 的 `keysounds/` 无 `miss`。Bestdori `sound/common/` 有 `miss.mp3` / `bad.mp3`，但解码均为数字静音（0 样本）。因此官方皮肤包缺 `miss` 仍属预期，`miss` 槽保留给票 07 原创默认包。
- 2026-12-08 补齐：Bestdori `sound/tapseskin/{skin}_rip/` 实际包含 `great.mp3`（GREAT 判定）、`good.mp3`（GOOD 判定）、`SE_RHYTHM_TAP_LONG.mp3`（HOLD 循环）等；直链形如 `https://bestdori.com/assets/jp/sound/tapseskin/skin00_rip/great.mp3`。这些额外载荷已入库素材仓（见下方入库条），主取件路径为 `assets-sync`；`scripts/dev/fetch-keysounds.mjs` 仅作旧快照 / 离线兜底，`materialize-packs.mjs` 自动写入 `samples.great`、`samples.good` 与 `samples.slideHoldLoop`。
- 官方 `tapseskin` 共 16 套皮肤：标准 `skin00`~`skin03` + 11 套活动/联动皮肤；每套都有 `perfect / great / good / flick / SE_RHYTHM_TAP_LONG / game_button`，包内没有 `bad` / `miss`；共享的 `sound/common/bad.mp3` / `miss.mp3` 存在但解码为数字静音，所以 BAD / MISS 实际不出声。注意 `skin02`/`skin03` 的 `SE_RHYTHM_TAP_LONG.mp3` 是数字静音（0.575s，peak=0），物化时会回退到 `skin00` 的同名文件；11 套活动皮肤的长条循环音均正常。
- 未收录项：11 套活动皮肤、`game_button.mp3`（UI 点击音）、`sound/se`、`sound/scenario`、`sound/voice` 等非打键音频。
- 2026-12-08 入库：`great.mp3` / `good.mp3` / `SE_RHYTHM_TAP_LONG.mp3` 已提交到素材仓 `AAO-Editor-Assets-Mirror`（commit `a4f66df`）。`update.sh` 的 `tools/build-key-sounds.mjs` 会从 `archive/` 重建这三类额外载荷，但不写入键音注册表，因此 **AAO-Editor 的 bundle 不变**；AAO Player 通过 `assets-sync` 取回后由 `materialize-packs.mjs` 自动消费。`fetch-keysounds.mjs` 保留为旧快照/离线兜底。

## 3. 开发期取件与测试口径

- 取件脚本：`node scripts/dev/fetch-test-bgm.mjs` → `.local-assets/test-media/bgm/bgm001.mp3`（gitignore，仅本地/真机验证）。
- `engine/aao-audio/tests/real_media.rs` 优先读 `AAO_TEST_BGM` / `AAO_TEST_KEYSOUND_DIR`，否则读上述 `.local-assets` 路径。
- `AAO_REQUIRE_REAL_MEDIA=1 cargo test --manifest-path engine/Cargo.toml --workspace` 强制要求真实素材存在；未设置时素材缺失会自动跳过并在输出中标记 `[skip]`。
- 真机 Debug 构建可把 `.local-assets/test-media` 嵌入 `aao-packs/test-media`（仅 Debug，Release 永不包含；目录名不能以下划线开头，否则会被 AAPT 默认忽略）；未嵌入时冒烟面板的 BGM 加载会返回失败提示。
- 发布前闸门：`scripts/verify/check-bundled-assets.mjs` 默认断言 Release 产物不含 `aao-packs/`；本地验收包需用 `--expect yes` 或 `AAO_EMBED_ASSETS=1` 检查。
