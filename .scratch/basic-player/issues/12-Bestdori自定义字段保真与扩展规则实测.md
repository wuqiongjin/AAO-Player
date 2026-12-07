# 12: Bestdori 自定义字段保真与扩展规则实测

- **Type**: `research`
- **Status**: `open`
- **Blocked by**: 无
- **Milestone**: 并行预研（服务未来扩展规则）

## 目标

在正式定型「复合滑尾方向键」「`BPM` 音符携带自定义字段实现视觉流速轴变速与 `0.0` 真时停」等 AAO 生态扩展规则前，对 Bestdori 写路径（`POST /api/post`）与读路径（`GET /api/post/details`）进行小样本真实保真测试，并验证主流旧模拟器（Bestdori 网页模拟器、Sonolus）对带扩展字段谱面的降级表现。

## 调研清单

1. **自定义字段保真矩阵（Bestdori 服务端实测）**：
   - 在合法白名单音符（`BPM` / `Single` / `Slide` / `Directional`）上附加命名空间扩展字段（例如 `aaoSpeed` / `aao: { ... }`），测试哪些类型（数字、字符串、布尔、嵌套对象）能通过 `POST /api/post` 且经 `GET /api/post/details` 原样回读不被剥离。
   - 核验同拍多个 `BPM` 或与 `Slide` 尾端点同 `(beat, lane)` 的 `Directional` 在 Bestdori 发帖与回读时的保真性。
2. **旧端优雅降级验证**：
   - 用 Bestdori 网页模拟器与 Sonolus 邦邦引擎加载上述实测谱面，确认不会崩溃或白屏（仅忽略 AAO 扩展字段按常规播放）。
3. **产出物**：
   - 调研报告落盘 `docs/research/bestdori-custom-fields-compat.md`；
   - 给出「AAO 扩展谱面规则 v1」字段命名建议与是否需要另开 ADR（同步涉及 AAO Editor 侧 ADR-0001 覆盖规则修订）。

## 锁测 / 验证

- 本票为 `research` 票，不改产品代码；所有结论必须附真实接口返回摘录（不含账号凭据）与可复现测试样例 JSON。
- **语料口径（2026-12-07 定案）**：一律使用真实谱面——实测样本从 Bestdori 拉取（官方谱 + 2～3 张社区谱，落 `.local-resource-packs/`，不入库），不再以合成谱替代；合成谱只保留 `chart-cross-repo-regression.mjs` 里的数值回归用途。

## Comments
