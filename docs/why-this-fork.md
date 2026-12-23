# 这个 fork 改了什么

最后更新：2026-12-23

本仓库是 [leookun/cursor-byok](https://github.com/leookun/cursor-byok) 的社区 fork。上游已归档（最后 push：2026-10-12）。本仓库不是官方继任者，也与 Cursor 官方无关。

## 上游归档之后的改动

- **Cursor RunInference 全链路。** v1.1.0 加上新的推理路径：请求与响应适配、工具、reasoning、图片与文件、replay state、取消、用量、上下文溢出和子代理模型解析。旧路径保留。[PR #26](https://github.com/dengfuping/cursor-byok/pull/26) 记录了 Cursor 3.35.4 的端到端验证；范围见[兼容性](./compatibility.md)。
- **来自真实故障的修复。** 请求准备阶段的取消、MCP server instructions 与 schema、MCP 展示名、编译后上下文的 token 分类、后台任务通知、默认 1M 上下文窗口。
- **文档与支持面。** 双语使用指南、[兼容性页](./compatibility.md)、issue 表单和 [安全策略](https://github.com/dengfuping/cursor-byok/blob/main/SECURITY.md)。

截至 2026-12-23，本仓库比上游多 31 个 commit、130 个文件。完整历史见 [v1.1.0 compare](https://github.com/dengfuping/cursor-byok/compare/v1.0.7...v1.1.0) 与 [releases](https://github.com/dengfuping/cursor-byok/releases)。

## 其它活跃 fork（当天快照，不是排名）

截至 2026-12-23 仍在维护的主要 fork。功能和数字以对方 README 为准。

| fork | 快照 | 它更强在哪 |
| --- | --- | --- |
| [Sakana-yuyu/cursor-byok](https://github.com/Sakana-yuyu/cursor-byok) | 180★，117,424 下载；v1.0.29（12-12） | Go 重写，功能面最广：多供应商（含 Gemini）、多 key 池、模型目录与自动停用、Grok Build、Multitask、深度诊断 |
| [komeadanagito/cursor-byok](https://github.com/komeadanagito/cursor-byok) | 26★；v1.1.23（12-22） | 多工具接管（Claude Code、Codex、Zed、Antigravity）、手机遥控、Android 端、语义检索 |
| [zkldwxz/cursor-byok](https://github.com/zkldwxz/cursor-byok) | 15★；v1.3.0-beta.1（12-10） | 只保 Cursor 3.31+，Google AI Ultra/Pi、Magpie、调用火焰图、诊断、DevTools、SSH 搜索 |
| [haohaomin/cursor-byok](https://github.com/haohaomin/cursor-byok) | 12★；v1.2.67（12-22） | 上游 issue / PR 清单、维护状态文档、中英俄三语 |
| 本仓库 | 0★，240 下载；v1.1.0（12-21） | 完整 Cursor RunInference 链路 + 旧路径，明确的[兼容性页](./compatibility.md) |

Star 和下载是当天的快照，会变。选 fork 不是站队：按你需要的功能选。

## 本仓库不做什么

- 不做多工具接管、手机遥控、relay
- 不做多 key 池、模型自动停用
- 不做 Gemini 原生 provider、Grok Build 支持
- 不接管上游 issue 区（上游只读）

需要上述功能，请用上面的对应 fork。本仓库只专注 Cursor 协议兼容。

## RunInference 那句话怎么查的

2026-12-23 下载了上面 4 个 fork 的 main 源码并搜索：只有本仓库有 `protocols/cursor/inference_v1.proto`、`server/src/cursor/inference/` 模块和 `server/tests/run_inference_*` 测试。Sakana-yuyu 的 RunInference 指 Grok Build；komeadanagito 只有一条注释；zkldwxz 与 haohaomin 没搜到对应代码。

这是一份源码快照，不预测其它 fork 未来的发布。若 release 或 README 与此不符，欢迎开 issue。
