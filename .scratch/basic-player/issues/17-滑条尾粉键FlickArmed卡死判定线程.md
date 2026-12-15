# 17: 滑条尾粉键 FlickArmed 导致判定线程死循环卡死

- **Type**: `bug`
- **Status**: `resolved`
- **Blocked by**: `02, 03, 04`
- **Milestone**: M1

## 现象与真机现场证据（2026-12-16）

- **真机症状**：Android 真机打歌过程中画面突然定格卡住，轨道/音符触控全部无响应，但背景音乐正常继续播放；右上角暂停按钮可点击弹出调试与暂停面板，点击「继续播放」后画面依然停留在卡住的那一帧。
- **现场进程/线程排查（PID `23556`，`com.aao.player`）**：
  - `ps -T -o TID,COMM,STAT,TIME,PCY,PRI -p 23556` 显示仅 `TID 23631`（`Thread-29`）处于 `R<`（运行态），已累计消耗 `00:06:49` CPU 时间（`se.sum_exec_runtime ≈ 338s`，`dumpsys cpuinfo` 占 `111%` CPU）。
  - 间隔 1s 读取 `/proc/23556/task/23631/stat`，`utime` 由 `28501` 增至 `28604`（+103 ticks/s，单核 100% 纯用户态自旋），`stime` 恒为 `4498`。
  - `23631` 即 `RenderSession::start` 派生并在 `android.rs:247` 通过 `vm.attach_current_thread()` 挂载到 ART 后的 `aao-gameplay` 线程；其余线程（主线程 `23556`、HWUI `RenderThread 23573`、JS `mqt_v_js 23579`、Oboe `AudioTrack 23629` / `aao-oboe-superv 23630`）均处于正常休眠/运行态。

## 根因

问题位于 `engine/aao-judge/src/engine.rs` 中 `JudgeEngine::check_held_slide_ticks`（`#L1557-L1561`）与 `JudgeEngine::advance_slide_cursor`（`#L727-L745`）对 `NoteState::FlickArmed` 的语义冲突：

1. 在 `handle_down` / `execute_down_candidate`（`#L909-L929`、`#L1141-L1180`）中，当未绑定手指的滑条（或直条）尾节点为粉键（`SlideNodeRole::End, flick: true`）且触发补接按下（`TouchPhase::Down`）时，会将该尾节点置为 `NoteState::FlickArmed { .. }`，等待后续 `Move`/`Up` 划动或超时结算，此时 `slide_states[si].next_cursor` 仍指向该尾节点。
2. 同帧 `JudgeEngine::step`（`#L482-L486`）随后调用 `check_held_slide_ticks`：
   - `while let Some(nidx) = self.slide_next_note_index(si)` 看到 `self.note_states[nidx] != NoteState::Pending`（因为处于 `FlickArmed`），便调用 `self.advance_slide_cursor(si)` 并执行 `continue;`。
   - 但 `advance_slide_cursor` 将 `Pending | FlickArmed` 均视为“未结算节点”而直接 `break`，不会推进 `next_cursor`。
   - 返回 `check_held_slide_ticks` 后再次 `continue;` 命中同一 `nidx`，形成纯用户态无限死循环，彻底卡死 `aao-gameplay` 线程（不再渲染下一帧、不再消费触控和命令队列）。

## 修复范围

- `engine/aao-judge/src/engine.rs`：`check_held_slide_ticks` 对 `NoteState` 显式分类处理——仅 `Skipped | Judged` 时推进游标并 `continue`，遇到 `FlickArmed`（以及非 `Tick` 的 `Pending`）时 `break` 退出当前滑条循环，交由 `expire_armed_flicks` 与后续帧 `Move`/`Up` 正常结算。
- `engine/aao-judge/tests/judge_engine.rs`：补齐回归单测（测试接缝：`JudgeEngine` 公开 API `load_chart` / `step` / `snapshot` / `finished_slides` / `session_result`）。

## 锁测 / 验证

1. **Rust 单测（TDD 红 → 绿）**：
   - `cargo test --manifest-path engine/Cargo.toml -p aao-judge --test judge_engine`：覆盖直条尾粉键补接进入 `FlickArmed` 后调用 `step()` 不死循环且可正常划出判 `PERFECT`、多段弯条尾粉键补接进入 `FlickArmed` 后 `step()` 正常推进与超时判 `MISS`。
2. **全量校验**：
   - `npm run rust:test`、`npm run typecheck`、`npm test`。
3. **真机验收（Android）**：
   - 构建内置真实素材的 APK 并安装到测试机，在打歌页复现“漏接前段后补接滑条尾粉键 / 连续点按滑条尾粉键”场景，确认画面保持 120Hz 流畅不卡死、暂停/继续正常响应。

## Comments

- 2026-12-16 建票并认领，完成真机现场根因定位。
- 2026-12-16 修复落地与全量验证通过：
  - `engine/aao-judge/src/engine.rs`：`check_held_slide_ticks` 改为显式 `match self.note_states[nidx]`，仅 `Skipped | Judged` 推进游标并 `continue`，遇到 `FlickArmed` 直接 `break` 交由 `expire_armed_flicks` 与后续帧 `Move`/`Up` 结算。
  - `engine/aao-judge/tests/judge_engine.rs`：新增回归单测 `recatch_slide_end_flick_does_not_hang_and_completes_cleanly`（先复现超时卡死红灯，修复后通过；覆盖直条尾粉键补接划出判 `PERFECT` 与多段弯条尾粉键补接超时判 `MISS`）。
  - 全量校验：`npm run rust:test`（含 `aao-judge` 10/10、`aao-render` lavapipe 快照矩阵、`aao-audio` 真实媒体）、`npm run typecheck`、`npm test`（8 suites / 42 tests）全绿。
  - 真机验收（Android `com.aao.player`，内置真实素材 `AAOPlayer-release.apk`）：`150030` 关闭 Auto 演示进入手动游玩，在首段滑条尾粉键（第 18 拍、第 5 轨）连续点按补接及暂停/继续/退出打歌页全流程正常，`aao-gameplay` 线程保持正常休眠与 VSync 渲染节拍（`utime +33 ticks/s`、`stime +13 ticks/s`，无 100% 单核自旋卡死），并可干净退出回到首页。
