# Issue tracker: Local Markdown

Issues and specs for this repo live as markdown files in `.scratch/`.

调研产出（端点实测、延迟压测、架构对照、复算脚本）放 `docs/research/`，不要堆进 `issues/`。票内只留结论与指向该目录的链接。

**Research 与 bug 追查的分工**：`docs/research/` 面向**跨票可复用**的事实与模型。单次 bug 的症状链、真机复现表、分阶段验收与结论边界默认写在票内（`## Comments` 或 `## 调查与复现`）；一次性探针脚本与原始 JSON 放 `.scratch/diagnostics/`（不入库）。

## Conventions

- One feature per directory: `.scratch/<feature-slug>/`
- The spec is `.scratch/<feature-slug>/spec.md`
- Implementation issues are one file per ticket at `.scratch/<feature-slug>/issues/<NN>-<slug>.md`, numbered from `01` — never a single combined tickets file
- Ticket state is recorded as a `Status:` line near the top of each issue file (`open` / `claimed` / `resolved`)
- Dependencies are recorded as a `Blocked by: NN, NN` line near the top
- Comments and conversation history append to the bottom of the file under a `## Comments` heading

## 文档职责边界（防漂移）

- `spec.md` 只写目标、范围边界与里程碑的语义定义，**不写票号与状态**。
- `map.md` 是票号 / 状态 / 依赖 / 决策指针的唯一索引；新增票只在 `map.md` 加一行。
- 只有范围本身变化（新增里程碑、工作改判 V1/V2）才改 `spec.md`；结票后只往 `map.md` 的 Decisions-so-far 追加指针。

## 票的 Type

`Type:` 记在票首（与 `Status:` 相邻），取值五类，**按"这张票要干什么"选，不按来源选**：

| Type | 用于 | 典型 |
| --- | --- | --- |
| `bug` | **缺陷**：实现偏离既有定案/ADR，或明显不符预期；修完 = 行为回到定案 | 判定错位、断触、音画漂移 |
| `feature` | **新能力**：此前不存在的语义/交互/反馈 | 偏移校准页、局域网测谱、资源源拉取 |
| `grilling` | **要用户拍板语义**：结果会改 ADR / CONTEXT；拍完的实现落点写进同一张票，不另开 | 新音符扩展规则字段、结算分制 |
| `chore` | **行为不变**：工程脚手架 / 重构 / 性能 / CI / 补测试 / 死代码清理 | Expo + Rust 骨架、构建流水线 |
| `research` | 只调研，产出结论与建议，不改代码 | Bestdori 自定义字段保真测试、机型音频延迟摸底 |

**测试要求（对 `bug` / `feature` 强制）**：正文必须有「锁测 / 验证」段，写清：
1. 哪条单测（Rust `cargo test` / TS `vitest`）看守该行为；
2. 单测覆盖不到的（真机音频延迟、120Hz 稳帧、多点触控手感、iPad 适配），写明真机验收清单或静态断言。

## Wayfinding operations

- **Map**: `.scratch/<effort>/map.md` — 决策与里程碑总索引（一条 = 一行指针 + 结论，不堆流水账）。
- **Child ticket**: `.scratch/<effort>/issues/NN-<slug>.md`
- **Frontier**: 扫描 `.scratch/<effort>/issues/` 中 `Status: open` 且所有 `Blocked by` 均为 `resolved` 的票，按编号推进。
- **不得把实现口径冒充用户定案**：未经过用户拍板的细节标「本轮实现口径（待验收）」，用户明确拍板的标「定案（用户 YYYY-MM-DD）」。
