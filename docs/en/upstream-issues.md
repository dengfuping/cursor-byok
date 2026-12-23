# Upstream backlog snapshot

Snapshot: 2026-12-23 · Upstream is archived and read-only. These are the 20 open upstream issues with the most comments at that time.

This is a reading list for this maintained fork, not a queue and not a claim that any issue is fixed. Statuses are mine and can be wrong; they will change only after a reproduction or a public report.

Statuses: `needs-repro` — no reproduction on current main yet; `possible-fix` — related changes exist in main but are not independently confirmed; `documented` — documented in the repo; `out-of-scope` — not part of this fork's 30-day focus or not implemented; `not-an-issue` — a discussion, not a bug.

| Issue | Comments | Status | Note |
| --- | ---: | --- | --- |
| [#440](https://github.com/leookun/cursor-byok/issues/440) 谷歌里面的claude模型用不了 | 7 | `needs-repro` |  |
| [#499](https://github.com/leookun/cursor-byok/issues/499) Connection failed. Please try again, orcontact support if the issue persists | 6 | `needs-repro` |  |
| [#172](https://github.com/leookun/cursor-byok/issues/172) 中途打断对话后，继续对话会丢失模型该轮对话模型已经输出及toolcall获取到的内容 | 5 | `possible-fix` | 取消/失败路径有相关修复（PR #23、#29、#30）；需在 v1.1.0 复测 |
| [#352](https://github.com/leookun/cursor-byok/issues/352) 新版本必须要安装证书吗 | 5 | `out-of-scope` | 本地 CA 是当前架构的一部分；没有已知绕过 |
| [#477](https://github.com/leookun/cursor-byok/issues/477) 子代理执行的时候卡住，一直卡在Planning next moves  子代理改成官方原版 模型 就可以正常执行子代理 | 5 | `possible-fix` | PR #26 包含子代理模型解析；仍需复现原问题 |
| [#121](https://github.com/leookun/cursor-byok/issues/121) 能否支持和cursor本身的模型共存 | 4 | `documented` | README 写明官方额度与自定义模型可并存 |
| [#175](https://github.com/leookun/cursor-byok/issues/175) StreamableHttp Mcp 工具在ssh 远程服务器上不工作 | 4 | `out-of-scope` | 远程 SSH 的 Streamable HTTP MCP 未验证 |
| [#297](https://github.com/leookun/cursor-byok/issues/297) 工具在长对话环境中的性能严重下降 | 4 | `needs-repro` |  |
| [#340](https://github.com/leookun/cursor-byok/issues/340) (V0.1.1)Cursor Multitask模式下，子任务完成直接Stopped中断停止了，父任务也没有继续 | 4 | `needs-repro` |  |
| [#389](https://github.com/leookun/cursor-byok/issues/389) Auto review Support | 4 | `out-of-scope` | Auto review 未实现 |
| [#86](https://github.com/leookun/cursor-byok/issues/86) 响应出现&lt;think&gt;标签时出现异常中断 | 3 | `needs-repro` |  |
| [#155](https://github.com/leookun/cursor-byok/issues/155) shell 超时 | 3 | `needs-repro` |  |
| [#184](https://github.com/leookun/cursor-byok/issues/184) gemini模型不支持吗？ | 3 | `out-of-scope` | 本项目没有 Gemini 原生 adapter；可看其它 fork |
| [#258](https://github.com/leookun/cursor-byok/issues/258) bug : getting response in chinese | 3 | `needs-repro` |  |
| [#292](https://github.com/leookun/cursor-byok/issues/292) 这个工具好像被之前不少卖cursor破解的拿去二开了😢 | 3 | `not-an-issue` | 讨论帖，不是 bug |
| [#429](https://github.com/leookun/cursor-byok/issues/429) 插件配置里面的谷歌模型没有最新的gemini 3.8 flash模型，只有3.7flash | 3 | `out-of-scope` | Gemini 模型目录 / 原生支持 |
| [#442](https://github.com/leookun/cursor-byok/issues/442) 突然不能用了 | 3 | `needs-repro` |  |
| [#53](https://github.com/leookun/cursor-byok/issues/53) 为啥总是reconnect呢，是RPM不够吗 | 2 | `needs-repro` |  |
| [#88](https://github.com/leookun/cursor-byok/issues/88) 配置的OpenAi模型出现Instructions are required | 2 | `needs-repro` |  |
| [#99](https://github.com/leookun/cursor-byok/issues/99) 关于批量添加模型和token用量统计的一点建议 | 2 | `out-of-scope` | 批量添加模型 / 用量统计的功能建议，不在 30 天范围 |

Upstream is read-only, so comments cannot be added there. Use this fork's [Discussions](https://github.com/dengfuping/cursor-byok/discussions) for reports.
