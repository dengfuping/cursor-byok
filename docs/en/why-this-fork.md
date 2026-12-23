# What this fork changes

Last updated: 2026-12-23

This is a community fork of [leookun/cursor-byok](https://github.com/leookun/cursor-byok). Upstream is archived (last push: 2026-10-12). This repository is not an official successor and is not affiliated with Cursor.

## Changes since upstream was archived

- **Cursor RunInference, end to end.** v1.1.0 adds the new inference path: request and response adaptation, tools, reasoning, images and files, replay state, cancellation, usage, context overflow and subagent model resolution. The legacy path is kept. [PR #26](https://github.com/dengfuping/cursor-byok/pull/26) records an end-to-end check on Cursor 3.35.4. See [Compatibility](./compatibility.md) for scope.
- **Fixes that came from real failures.** Cancellation while a request is preparing, MCP server instructions and schemas, MCP display names, token accounting for compiled context, background task notifications, and the 1M default context window.
- **Docs and a support surface.** A bilingual guide, a [compatibility page](./compatibility.md), issue forms and a [security policy](https://github.com/dengfuping/cursor-byok/blob/main/SECURITY.md).

The repository is 31 commits and 130 files ahead of upstream as of 2026-12-23. Full history: [compare v1.1.0](https://github.com/dengfuping/cursor-byok/compare/v1.0.7...v1.1.0) and [releases](https://github.com/dengfuping/cursor-byok/releases).

## Active alternatives (snapshot, not a ranking)

These are the other actively maintained forks on 2026-12-23. Check their own README for current features.

| Fork | Snapshot | What it is stronger at |
| --- | --- | --- |
| [Sakana-yuyu/cursor-byok](https://github.com/Sakana-yuyu/cursor-byok) | 180★, 117,424 downloads; v1.0.29 (12-12) | A Go rewrite with the broadest feature set: multi-provider support (including Gemini), multi-key pools, model catalogue and auto-disable, Grok Build, Multitask, deeper diagnostics |
| [komeadanagito/cursor-byok](https://github.com/komeadanagito/cursor-byok) | 26★; v1.1.23 (12-22) | Multi-tool takeover (Claude Code, Codex, Zed, Antigravity), phone remote, Android client, semantic search |
| [zkldwxz/cursor-byok](https://github.com/zkldwxz/cursor-byok) | 15★; v1.3.0-beta.1 (12-10) | Cursor 3.31+ only, Google AI Ultra/Pi, Magpie, call flamegraphs, diagnostics, DevTools, SSH search |
| [haohaomin/cursor-byok](https://github.com/haohaomin/cursor-byok) | 12★; v1.2.67 (12-22) | Upstream issue and PR ledgers, maintenance-status docs, Chinese/English/Russian docs |
| this fork | 0★, 240 downloads; v1.1.0 (12-21) | The complete Cursor RunInference path plus the legacy path, and an explicit [compatibility page](./compatibility.md) |

Stars and downloads are a one-day snapshot and change. Picking a fork is not a loyalty contest: use the one that matches the feature you need.

## What this fork does not do

- no multi-tool takeover, phone remote, or relay
- no multi-key pool or automatic model disabling
- no native Gemini provider or Grok Build support
- no upstream issue-board ownership (upstream is read-only)

If you need any of those, use one of the forks above. This fork focuses on Cursor protocol compatibility.

## How the RunInference claim was checked

On 2026-12-23, the `main` source of the four forks above was downloaded and searched. Only this fork contained `protocols/cursor/inference_v1.proto`, the `server/src/cursor/inference/` modules, and the `server/tests/run_inference_*` tests. Sakana-yuyu's RunInference references are for Grok Build; komeadanagito has one comment; zkldwxz and haohaomin had no matching code.

This is a source snapshot, not a statement about other forks' future releases. If a release or README contradicts it, please open an issue.
