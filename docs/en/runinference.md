# RunInference notes

Last updated: 2026-12-23

These are maintainer notes on the Cursor RunInference path added in v1.1.0. They are not a protocol specification; the captured proto lives in [`protocols/cursor/inference_v1.proto`](https://github.com/dengfuping/cursor-byok/blob/main/protocols/cursor/inference_v1.proto).

## The two paths

The legacy path is `agent.v1`: Cursor sends an `AgentRunRequest` and streams events through `BidiAppend`. The RunInference path uses a different set of client frames:

| Client frame | What it does |
| --- | --- |
| `RunInferenceRunRequest` | starts a run and names the requested model |
| `RunInferenceInvokeModel` | asks the local server to make one model call; carries `InferenceStreamRequest` |
| `RunInferenceCancelInvocation` | cancels one invocation |
| `RunInferenceResolveSubagentModels` | resolves a subagent model by hash, id, or name |
| `RunInferenceFinishRun` / heartbeat | ends the run / keeps it alive |

The answer comes back as `InferenceStreamResponse` items: text, thinking, tool calls, usage, and the canonical `response_info`.

## Where it lives

| File | Responsibility |
| --- | --- |
| `server/src/cursor/protocol/inference.rs` | decodes and classifies the RunInference client frames |
| `server/src/cursor/inference/request.rs` | projects `InferenceStreamRequest` into the internal `ModelRequest` |
| `server/src/cursor/inference/response.rs` | turns provider `ModelEvent`s into `InferenceStreamResponse` and `response_info` |
| `server/src/cursor/transport/inference.rs` | `InferenceHub`: routes by `request_id` and per-invocation cancellation token |
| `server/src/api/cursor/inference_sse.rs` | the `RunInferenceSSE` response stream |

## The four things that are easy to miss

1. **Projection.** Messages, tool definitions, reasoning, tool results, images and files, replay state and requested-model parameters all change the request. A request that works in a short chat can still be wrong for a subagent or a replayed turn.
2. **Stream shape.** Text, thinking, tool calls, usage and `response_info` all have to match. A gzip-compressed `invoke_model` must decode to the same request.
3. **Lifecycle.** A cancellation can arrive while a request is still being prepared. Context overflow has to keep its own classification instead of being replaced by a later terminal error. Subagent model resolution has to accept hashes, ids and names.
4. **Coexistence.** The legacy `agent.v1` path is still there and must not regress.

## The current gate

`main` still patches Cursor's Statsig bootstrap and removes `run_inference*` gates and configs (`server/src/cursor/services/analytics.rs`, `disable_run_inference`). The current client therefore stays on `agent.v1`.

The RunInference path is implemented and tested. It is not the default path in these builds. If that changes, [Compatibility](./compatibility.md) will say so.

## What is tested

- `server/tests/run_inference_provider.rs` and `server/tests/run_inference_frames.rs`: 39 test attributes covering tools, reasoning and tool results, replay state, requested model parameters, subagent model resolution, cancellation, gzip, context overflow, images and files, concurrent tool calls.
- [PR #26](https://github.com/dengfuping/cursor-byok/pull/26) records the expansion of RunInference-specific tests from 18 to 50, a full `cargo test --workspace --no-fail-fast` run (388 passed), and a maintainer-run Cursor 3.35.4 end-to-end check.
- They use a fake provider. They do not prove a particular provider, model, OS or Cursor build works. See [Compatibility](./compatibility.md) for the limits.

Corrections and missing cases are welcome in [Discussions](https://github.com/dengfuping/cursor-byok/discussions).
