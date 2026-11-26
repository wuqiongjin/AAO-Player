# Domain Docs

How the engineering skills should consume this repo's domain documentation when exploring the codebase.

## Before exploring, read these

- **`CONTEXT.md`** at the repo root, or
- **`CONTEXT-MAP.md`** at the repo root if it exists — it points at one `CONTEXT.md` per context. Read each one relevant to the topic.
- **`docs/adr/`** — read ADRs that touch the area you're about to work in.
- **`docs/research/`** — 调研笔记与实测报告（例如 Bestdori API、移动端音频延迟实测、AAO Editor 复用清单）。不是决策；决策仍以 ADR 为准。单次 bug 追查默认落在 issue + 本机 diagnostics，见 `docs/agents/issue-tracker.md`。

If any of these files don't exist, **proceed silently**. Don't flag their absence; don't suggest creating them upfront. The `/domain-modeling` skill (reached via `/grill-with-docs` and `/improve-codebase-architecture`) creates them lazily when terms or decisions actually get resolved.

## File structure

Single-context repo:

```
/
├── CONTEXT.md
├── docs/adr/           ← 已拍板的决策
├── docs/research/      ← 调研笔记与实测报告（非决策、不进票目录）
├── app/                ← React Native UI 壳
├── modules/            ← 原生桥接模块
└── engine/             ← Rust 跨端打歌核
```

## Use the glossary's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term as defined in `CONTEXT.md`. Don't drift to synonyms the glossary explicitly avoids.

If the concept you need isn't in the glossary yet, that's a signal — either you're inventing language the project doesn't use (reconsider) or there's a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an existing ADR, surface it explicitly rather than silently overriding:

> _Contradicts ADR-0001 (hot-path zero JS) — but worth reopening because…_
