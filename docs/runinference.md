# RunInference 笔记

最后更新：2026-12-23

这是维护者关于 v1.1.0 新增的 Cursor RunInference 链路的笔记，不是协议规范。抓到的 proto 在 [`protocols/cursor/inference_v1.proto`](https://github.com/dengfuping/cursor-byok/blob/main/protocols/cursor/inference_v1.proto)。

## 两条路径

旧路径是 `agent.v1`：Cursor 发 `AgentRunRequest`，并通过 `BidiAppend` 流式送事件。RunInference 用的是另一组客户端帧：

| 客户端帧 | 作用 |
| --- | --- |
| `RunInferenceRunRequest` | 开始一次 run，并指明请求的模型 |
| `RunInferenceInvokeModel` | 要求本地服务做一次模型调用，里面是 `InferenceStreamRequest` |
| `RunInferenceCancelInvocation` | 取消某一次 invocation |
| `RunInferenceResolveSubagentModels` | 按 hash、id 或 name 解析子代理模型 |
| `RunInferenceFinishRun` / heartbeat | 结束 run / 保活 |

回答按 `InferenceStreamResponse` 流回来：text、thinking、工具调用、usage 和规范的 `response_info`。

## 代码在哪

| 文件 | 职责 |
| --- | --- |
| `server/src/cursor/protocol/inference.rs` | 解码并分类 RunInference 客户端帧 |
| `server/src/cursor/inference/request.rs` | 把 `InferenceStreamRequest` 投影成内部 `ModelRequest` |
| `server/src/cursor/inference/response.rs` | 把 provider 的 `ModelEvent` 变成 `InferenceStreamResponse` 与 `response_info` |
| `server/src/cursor/transport/inference.rs` | `InferenceHub`：按 `request_id` 路由，每次 invocation 有独立取消 token |
| `server/src/api/cursor/inference_sse.rs` | `RunInferenceSSE` 响应流 |

## 最容易漏的四件事

1. **投影。** messages、工具定义、reasoning、工具结果、图片与文件、replay state、请求的模型参数都会改变请求。短聊天没问题，子代理或重放的对话不一定。
2. **流的形状。** text、thinking、工具调用、usage、`response_info` 都要对得上。gzip 的 `invoke_model` 必须解出同样的请求。
3. **生命周期。** 取消可能在请求还在准备时到达；context overflow 要保住自己的分类，不能被后来的 terminal error 覆盖；子代理模型解析要认 hash、id 和 name。
4. **并存。** 旧 `agent.v1` 路径还在，不能退化。

## 现在的开关

`main` 仍然修改 Cursor 的 Statsig bootstrap，移除 `run_inference*` 的 gate 和 config（`server/src/cursor/services/analytics.rs` 的 `disable_run_inference`），所以当前客户端仍走 `agent.v1`。

RunInference 链路已实现、有测试，但现在的构建里不是默认路径。什么时候变了，[兼容性](./compatibility.md)页会写。

## 验证到哪一步

- `server/tests/run_inference_provider.rs` 与 `server/tests/run_inference_frames.rs`：39 个 test attribute，覆盖工具、reasoning 与工具结果、replay state、请求的模型参数、子代理模型解析、取消、gzip、上下文溢出、图片与文件、并发工具调用。
- [PR #26](https://github.com/dengfuping/cursor-byok/pull/26) 记录 RunInference 相关测试从 18 个扩到 50 个、`cargo test --workspace --no-fail-fast` 388 passed，以及维护者在 Cursor 3.35.4 上的端到端验证。
- 测试使用 fake provider，不能证明某个具体服务商、模型、系统或 Cursor 版本一定可用。边界见[兼容性](./compatibility.md)。

缺的用例、写错的细节，欢迎到 [Discussions](https://github.com/dengfuping/cursor-byok/discussions) 说。
