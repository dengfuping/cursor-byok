# 兼容性

最后更新：2026-12-23 · 适用于 `main` 与最新发布 v1.1.0

这页只记录项目实际检查过的内容。「未知」表示没有验证，不代表不能用。Cursor 每次升级都带来新的验证题。

> **当前客户端实际走哪条路。** `main` 仍然会修改 Cursor 的 Statsig bootstrap，让客户端走 `agent.v1`（`server/src/cursor/services/analytics.rs`，`disable_run_inference`）。下面写的 RunInference 链路已实现、有测试，但在现在的构建里不是默认路径。这一点哪天变了会在本页写清。

## 协议与能力

| 领域 | 状态 | 证据 |
| --- | --- | --- |
| Cursor RunInference 链路：请求和响应、工具、reasoning、图片与文件、replay state、取消、用量、上下文溢出、子代理模型解析 | 自动化测试通过 | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26)；[run_inference_provider.rs](https://github.com/dengfuping/cursor-byok/blob/main/server/tests/run_inference_provider.rs)、[run_inference_frames.rs](https://github.com/dengfuping/cursor-byok/blob/main/server/tests/run_inference_frames.rs)，共 39 个 test attribute；v1.1.0 |
| 旧版 Cursor 推理路径 | 与 RunInference 并存，未删 | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26) 与 [v1.1.0 release](https://github.com/dengfuping/cursor-byok/releases/tag/v1.1.0) |
| Cursor 3.29.x 报告的 `BidiAppend` 加 `data_binary` | 已修 | [PR #1](https://github.com/dengfuping/cursor-byok/pull/1)；[报错排查](./troubleshooting.md) |
| 其它 Cursor 版本和其它功能 | 未验证，直到有人报告 | 用 [issue 表单](https://github.com/dengfuping/cursor-byok/issues/new/choose) |

## 证据里出现过的 Cursor 版本

| Cursor | 仓库里的说法 | 范围 |
| --- | --- | --- |
| 3.35.4 | [PR #26](https://github.com/dengfuping/cursor-byok/pull/26)："Real Cursor 3.35.4 end-to-end validation: tool loops, parallel tools, cancellation, subagents, gzip, summarization, context overflow and image attachment" | 维护者做的端到端验证 + 自动化测试；不是每个版本每项功能的矩阵 |
| 3.29.x | [PR #1](https://github.com/dengfuping/cursor-byok/pull/1)：`BidiAppend` 的 `data_binary` | v1.0.2 的特定修复 |
| 3.28 | [PR #29](https://github.com/dengfuping/cursor-byok/pull/29)：Cursor 3.28 的 `shouldShowImmediateErrorMessage` 路径 | 针对该版本错误恢复的修复；不是完整兼容性承诺 |

其它版本未知。PR #26 还报告 RunInference 相关的自动化测试从 18 个增至 50 个；仓库里的两个集成测试文件共 39 个 test attribute。

## Cursor 版本实测回报

这部分缺你的帮助。截至 2026-12-23，还没有公开的逐版本回报。如果你用某个 Cursor 版本成功，告诉我；如果失败，请报 bug。

请附上：

- Cursor 版本和操作系统
- cursor-byok 版本
- 命中哪条路径：RunInference 还是旧路径
- 模型协议与服务商（不要填 key）
- 试过哪些操作：聊天、工具调用、MCP、Skills、子代理、图片
- 结果，或去掉密钥后的完整报错

## 自动化测试覆盖了什么

RunInference 测试使用 fake provider，覆盖工具定义与调用、reasoning 和工具结果、replay state、请求的模型参数、子代理模型解析、取消、gzip、上下文溢出、图片与文件内容、并发工具调用。

它们不能证明某个具体的外部服务商、模型、Cursor 版本或操作系统一定可用。「已验证」指有测试或复现有链接可查，不是对你环境的保证。

## 怎么加一行

按上面的信息开一个 bug report。报告能复现后，会附上 issue 或 release 链接写进这页。欢迎纠正。
