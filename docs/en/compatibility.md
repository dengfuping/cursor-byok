# Compatibility

Last updated: 2026-12-23 · Applies to: `main` and the latest release, v1.1.0

This page records what the project has actually checked. `unknown` means untested, not broken. A Cursor release is a new claim to verify.

> **Where the client runs today.** `main` still patches Cursor's Statsig bootstrap to keep the client on `agent.v1` (`server/src/cursor/services/analytics.rs`, `disable_run_inference`). The RunInference path below is implemented and tested; it is not the default path in these builds. We will say here when that changes.

## Protocol and feature coverage

| Area | Status | Evidence |
| --- | --- | --- |
| Cursor RunInference path: request and response shapes, tools, reasoning, images and files, replay state, cancellation, usage, context overflow, subagent model resolution | Verified by automated tests | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26); [run_inference_provider.rs](https://github.com/dengfuping/cursor-byok/blob/main/server/tests/run_inference_provider.rs), [run_inference_frames.rs](https://github.com/dengfuping/cursor-byok/blob/main/server/tests/run_inference_frames.rs) — 39 test attributes in total; v1.1.0 |
| Legacy Cursor inference path | Kept alongside RunInference | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26) and the [v1.1.0 release](https://github.com/dengfuping/cursor-byok/releases/tag/v1.1.0) |
| `BidiAppend` with `data_binary` (reported with Cursor 3.29.x) | Fixed | [PR #1](https://github.com/dengfuping/cursor-byok/pull/1); [Troubleshooting](./troubleshooting.md) |
| Other Cursor builds and other features | Unknown until reported | Use the [issue forms](https://github.com/dengfuping/cursor-byok/issues/new/choose) |

## Cursor versions referenced in the evidence

| Cursor | What the repo says | Scope |
| --- | --- | --- |
| 3.35.4 | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26): "Real Cursor 3.35.4 end-to-end validation: tool loops, parallel tools, cancellation, subagents, gzip, summarization, context overflow and image attachment" | A maintainer-run end-to-end check plus automated tests; not a per-feature matrix for every build |
| 3.29.x | [PR #1](https://github.com/dengfuping/cursor-byok/pull/1): `BidiAppend` with `data_binary` | A specific fix in v1.0.2 |
| 3.28 | [PR #29](https://github.com/dengfuping/cursor-byok/pull/29): Cursor 3.28's `shouldShowImmediateErrorMessage` path | A fix that targets this version's error recovery; not a full compatibility claim |

Other versions are unknown. PR #26 also reports that RunInference-specific automated tests grew from 18 to 50; the two integration test files in this repo contain 39 test attributes.

## Cursor build reports

This is the part that needs your help. At 2026-12-23, no public version-by-version reports have been collected yet. If you use a Cursor build successfully, say so; if it fails, file a bug report.

Please include:

- Cursor version and operating system
- cursor-byok version
- which path you hit: RunInference or the legacy path
- model protocol and provider (not the key)
- which operations you tried: chat, tool calling, MCP, Skills, subagent, images
- the result, or the exact error with secrets removed

## What the automated tests cover

The RunInference tests use a fake provider. They cover tool definitions and tool calls, reasoning and tool results, replay state, requested model parameters, subagent model resolution, cancellations, gzip payloads, context overflow, image and file content, and concurrent tool calls.

They do not prove that a particular external provider, model, Cursor build, or operating system works. "Verified" means a test or reproduction exists at the linked path; it is not a guarantee for your setup.

## Adding a row

Open a bug report with the information above. When a report is reproduced, it is added to this page with a link to the issue or release. Corrections are welcome.
