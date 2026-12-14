# 16: 打歌 HUD、打击特效与 HOLD 循环音对齐精修

- **Type**: `bug`
- **Status**: `resolved`
- **Blocked by**: `03, 04, 14, 15`
- **Milestone**: M0 / M1 过渡（票 05 之前）
- **上游对齐基线**: `AAO-Editor` commit `07c92a98`（`feat(basic-editor-305): 粘贴 past-end 改按落子后秒域与区间峰值校验`）
  - 对应上游模块：`src/preview/video/sim/simHud.ts`、`src/preview/video/sim/simGeometry.ts`、`src/preview/video/sim/simField.ts`、`src/preview/video/sim/simSprites.ts`

## 目标

修复当前打歌页真机（iPad 2388×1668 等）暴露出的 8 项视觉、HUD 布局与 HOLD 音频问题，并与 `AAO-Editor`（commit `07c92a98`）及 [票 15](./15-CI离屏渲染快照矩阵与lavapipe门禁.md) 提出的 HUD 同源缩放约定对齐。

## 根因清单（2026-12-14 核对）

1. **AUTO 判定字偏大**：`JUDGE_REGIONS`（[materialize-packs.mjs](../../../scripts/dev/materialize-packs.mjs)）紧裁切 `h=63`（不含 `AAO-Editor` `JUDGE_BOXES` 的 79px 发光留白），而 `scene.rs` 按 `0.075 * surface_h` 绘制，相当于 `0.094 H` 含留白框（4:3 平板下单字高 125px、`AUTO` 宽 373px ≈ 1.35 轨宽，未来 `PERFECT` 将宽达 ~2 轨）。
2. **右侧 COMBO 偏下**：`scene.rs` `anchor_y = 0.44 * surface_h`，在 4:3 平板判定线 `0.758 H` 下，数字+`COMBO` 标签落至 `0.38~0.544 H`，贴近赛道中下段。
3. **分数条填充错位**：`emit_four_slice` 按 `ky = box_h / 132.0` 固定左/右端帽（60 / 33 px），但 `band_x` / `band_w` 按整图线性比例 `box_w * (64/593)` 计算，导致填充左缘右偏 ~19.5s px、宽度窄 ~22s px；且 `ScoreFill` 仅采样 `[tier_u0, tier_u0 + span * frac]` 而非整窗 `[tier_u0, tier_u1]`，缺少 `bandRadius = 0.15` 圆角裁剪与低分最小粒宽 `max(band.h * 1.7, band.w * frac)`。
4. **分数条刻度上下放反**：`AAO-Editor` `drawLetters` 为字母在上（`band.y + band.h * 0.38 + 7*s`）、`▽` 刻度在下（`band.y + band.h * 0.84`）；`scene.rs` 将 `tick_triangle_uv()` 放到 `band_y + 2*s`、字母放到 `band_y + 12*s`，且受 #3 `band_x` 偏移与 `"SS"` 粗估居中影响。
5. **生命值计数格式与样式错误**：`scene.rs` 硬编码灰黑色 `"1000"`；`AAO-Editor` 为绿色 `#3cb44a` 的 `{life}/1000`（如 `1000/1000`、`800/1000`，扣分扣分子），右对齐于 `x + w - 14 * ky`、`y + h * 0.79`。
6. **生命条填充错位**：同 #3 根因，`gx / gw` 按 `life_w * (82/540)` 而非 `life_x + (78 + inset) * ky` 计算，导致绿条左偏 ~5.4s px 压到左侧深色外框上，且缺少圆角裁剪。
7. **HOLD 循环音两段之间有空白间隙**：真实包 `SE_RHYTHM_TAP_LONG.mp3` 含 LAME 编码器延迟与尾垫（实测 `skin00` `delay=576, pad=1515`、`skin01` `delay=576, pad=633`），而 `decode.rs` 使用 `FormatOptions::default()`（`enable_gapless = false`）未剥离，且 `mixer.rs` 直接从头到尾硬回绕、未修剪首尾静音及做循环点平滑拼接。
8. **打击特效与长条按住特效未对齐 `AAO-Editor`**：`scene.rs` 对所有音符一律只画 `tile_uv(0, 1)`（即 Skill 专用 `star` 图块），且窗口仅 `0.4s`；未实现 `Tap/Slide`、`Flick`、`Skill`、`Directional` 各自的多层图块与径向圆组合（`SIM_SPRITE_EFFECT` 0.6s）；长条按住特效漏掉了底层扁平按住帽音符与对转双层旋转环（`1×` 与 `0.75×`）。

## 定案口径（用户 2026-12-14 确认）

- **Q1=A（判定字跨端基准）**：按同源比例（`s` / `design_h`）缩放判定字，避免 4:3 平板偏大、保证 `PERFECT` 宽度可控在约 1.0~1.2 轨宽内；具体视觉倍率经交互原型确认后写入代码。
- **Q2=OK（COMBO 位置）**：将 `anchor_y` 上移至 `0.34~0.36 H` 附近，具体值经原型确认；同时检查手机 20:9 与平板 4:3 横坐标留白。
- **Q3=OK（顶栏修复范围 + 同源缩放）**：按 `ky` 修正分数条与生命条内槽坐标、增加 `bandRadius = 0.15` 圆角裁剪、使用完整 `barA` tier UV 窗 + 低分最小粒宽、修正 `C/B/A/S/SS` 与 `▽` 上下顺序及居中、改为绿色 `{life}/1000`；并按 [票 15](./15-CI离屏渲染快照矩阵与lavapipe门禁.md) 要求使 HUD 缩放与分档同源。暂维持 `font.rs` 点阵字管线，不引入 `+增量` 飘字。
- **Q4=OK（生命值接口）**：渲染侧引入 `life` / `max_life`（默认 `1000 / 1000`）驱动分子文案与绿条宽度，并在原型与单测中验证 `800/1000` 态（后续票 05 直接接入动态扣血）。
- **Q5=OK（HOLD 音无缝循环）**：`decode.rs` 开启 `enable_gapless: true`；对 `slide_hold_loop` 增加首尾静音阈值裁剪 + 短时交叉淡入淡出（crossfade）无缝闭环预处理。
- **Q6=OK（特效 100% 对齐 `AAO-Editor`）**：完整移植 `SIM_SPRITE_EFFECT`（`0.6s` 打击窗口、`0.2s` 轨道闪、`Tap/Slide` / `Flick` / `Skill` / `Directional` 各层）与 `drawHoldEffects`（按住帽音符 + `connectionRing` + 正反双层 `rotatingRing`）。
- **Q7=OK（先原型确认再改代码）**：先产出交互式视觉原型对齐 #1~#6 参数，确认定稿后统一落地 Rust 与回填票 15 矩阵断言。

## 锁测 / 验证

- `aao-render`：`scene_and_offscreen` / `snapshot_matrix` 验证顶栏在 7 档比例下不越安全区、左右不重叠、档内宽占屏比恒定，且覆盖 `800/1000` 局部生命条与各音符打击特效渲染不崩溃。
- `aao-audio`：新增单测验证 gapless 解码 + `slide_hold_loop` 静音裁剪与交叉淡入淡出闭环后，循环接缝处无零样本空白且 RMS/相位过渡连续；使用真实 `skin00/SE_RHYTHM_TAP_LONG.mp3`（`AAO_REQUIRE_REAL_MEDIA=1`）断言循环缓冲区首尾无静音间隙。
- 真机验收（iPad 2388×1668 + 20:9 安卓手机）：确认判定字尺寸、COMBO 高度、分数条/生命条对齐、`1000/1000` 文案、HOLD 长按无断层、各类音符打击特效观感与 `AAO-Editor` 一致。

## Comments

- 2026-12-14 立项，承接自 [map.md](../map.md) Fog「打歌 HUD 与布局精修」及用户真机截图反馈 8 项；原型确认中。
- 2026-12-14 真实素材原型确认定稿（Preset B：`judge_h = 0.056 * design_h`，`combo_y = 0.35 * surface_h`，HUD 缩放改与 `StageTier` 同源：`score_box.w / usable_w` 平板恒 `~34.0%`、手机恒 `~25.65%`）并完成全部代码实现与测试验证：
  - `engine/aao-audio/src/{decode.rs,pcm.rs,engine.rs,lib.rs}` + `engine/aao-engine/src/audio_ffi.rs`：新增 `decode_slide_hold_loop_file`（Symphonia `enable_gapless: true`）与 `prepare_seamless_hold_loop`（裁剪首尾静音 + 15ms raised-cosine 回绕交叉淡化），消除 `SE_RHYTHM_TAP_LONG.mp3` 循环接缝间隙。
  - `engine/aao-render/src/{config.rs,geometry.rs,lib.rs,scene.rs,font.rs}`：新增 `RenderConfig::life`（`0..=1000`，默认 `1000`）与 `HudLayout::compute`；按 4-slice `ky` 精确对齐 `score_band` 与 `life_fill_max`、`bandRadius = 0.15` 圆角裁剪、`ScoreFill` 完整 tier UV 与低分最小粒宽、Rank 字母深色描边在上 + `▽` 刻度在下、绿色 `#3cb44a` `{life}/1000`、竖向 `#6eff69->#47aa43` 生命条；完整移植 `AAO-Editor`（`07c92a98`）`SIM_SPRITE_EFFECT`（`0.6s` `Tap/Slide`/`Flick`/`Skill`/`Directional` 分层特效）与 `drawHoldEffects`（扁平按住帽 + `connectionRing` + 正反双层 `rotatingRing`），保持 3 批次 `draw_call_count <= 24`（O(1)），并将 `font.rs` 径向光晕收紧为 `(1 - dist)^2`。
  - 验证：`AAO_REQUIRE_GPU=1 AAO_REQUIRE_REAL_MEDIA=1 cargo test --manifest-path engine/Cargo.toml --workspace` 全绿（含 `mixer` 7 项、`real_media` 5 项、`geometry_and_band` 13 项、`scene_and_offscreen` 4 项、`shaders_and_packs` 2 项、`snapshot_matrix` 7 档比例 + HUD 回填断言），`cargo clippy --workspace --all-targets` 零警告，`npm test`（8 suites / 42 tests）全绿，并已对真实素材包离屏渲染预览图（`2388×1668`、`2400×1080`）逐项目视复核。
  - 待定/待办：维持 `claimed`，待真机（iPad 2388×1668 + 安卓 20:9）复核手感/音效后结票。
- 2026-12-14 二轮真机反馈回修（已原型对比试听定稿并实现）：
  1. **修复 `audio_ffi.rs` 解码入口错接与 HOLD 方案升级 v2**：定位真机 `Start Stream` 仍可闻明显空白间隙的根本原因是 `engine/aao-engine/src/audio_ffi.rs` 中 `aao_audio_load_key_sound` 与 `aao_audio_load_slide_hold_loop` 错位调用（后者仍调用未剥离 gapless 的 `decode_audio_file`）；已互换修正并在 `audio_ffi::ffi_loader_tests` 及 `ffi_smoke::c_abi_loads_slide_hold_loop_and_clears_slot` 补齐锁测。同步按原型试听定稿方案 v2 升级 `prepare_seamless_hold_loop`（8 ms 窗口 RMS 稳态裁切 + 10 ms 起振跳过 + 互相关锁相 + 35 ms `sin/cos` 等功率交叉淡化）及 `AudioBuffer::sample_hermite_loop` 循环取模插值（`skin00` 实测 `head10ms=0.05521 / tail10ms=0.05580 / body=0.05671`）。
  2. **右上角生命条双段高光**：`font.rs` 扩展为 `256×256` 程序化图集，新增 `LIFE_GAUGE_UV`（`#6eff69` 占 0..46% → 46..54% 过渡 → `#47aa43` 占 54..100%），解决纯顶点线性插值丢失双段高光问题。
  3. **分数条高清抗锯齿 `C/B/A/S/SS` 字母**：`font.rs` 预烘焙 SDF 解析矢量字模（纯白填充 + `#282e3a` @ 0.56 柔和描边）与平滑 `RANK_TICK_UV`（`▽`），`scene.rs` 按 `min(18.5*s, 0.76*band.h)` 绘制，彻底消除低分 `5×7` 浓黑描边被线性过滤糊穿成黑字的问题；已通过 `2412×1080` 离屏裁剪截图对比图 2 复核。
- 2026-12-14 结票（用户确认，覆盖 commit `eaafe273`）：8 项根因修复、二轮真机反馈回修及票 15 HUD 矩阵断言回填均已落地，票面收口。
