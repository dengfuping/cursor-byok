# cursor-byok 使用指南

cursor-byok 是一个运行在本机的 Cursor 模型网关：它在你的电脑上开一个服务，把 Cursor 发出的 Agent 请求转到你配置的模型服务，同时保留 Cursor 的工具调用、Skills、MCP 和多轮对话。

- 你的 API Key、模型配置、会话数据只保存在本机
- 支持 OpenAI Responses / Chat Completions 和 Anthropic Messages 三类接口
- 与 Cursor 官方账号并存：官方额度和自定义模型可以随时切换

::: tip 维护状态
本仓库是 [leookun/cursor-byok](https://github.com/leookun/cursor-byok) 的维护版。原仓库已归档，不再接收修复或发版；请从这里下载安装包、阅读文档和反馈问题。
:::

::: warning 与 Cursor 官方的关系
本项目是独立开源项目，与 Cursor 或其开发者没有关联。你连接的模型服务商可能按用量收费。
:::

## 五分钟上手

1. **下载安装**：从 [GitHub Releases](https://github.com/dengfuping/cursor-byok/releases/latest) 下载对应系统的安装包。
2. **初始化本地 CA**：打开侧边栏的 **Cursor**，点 **初始化 CA**，按提示在终端执行授权命令，完成后点 **我已初始化，刷新**。详见[下载与安装](./install.md)。
3. **添加模型**：在 **Cursor** 页面点 **添加模型**，填写服务器地址、API Key、模型名称，然后点 **保存并测试**。
4. **开启接管**：测试通过后打开 **开启接管 Cursor** 开关。
5. **重启 Cursor**：完全退出 Cursor（不是关窗口），重新打开后新开一个对话，在模型列表里手动选择你配置的模型。

::: tip 不要选 Auto
Auto 只会使用 Cursor 官方模型，不会走你配置的模型通道。没有官方额度时必须手动选择自定义模型。
:::

## 接下来看什么

| 你的问题 | 去看 |
| --- | --- |
| 装不上、CA 授权失败、Cursor 里看不到模型 | [下载与安装](./install.md) |
| 不知道选哪种协议、字段怎么填 | [模型通道](./models.md) |
| 怎么查看用量、调用记录和详细请求 | [数据概览与调用记录](./usage.md) |
| 插件怎么配置、怎么授权第三方账号 | [插件配置](./plugins.md) |
| TAB 补全不走我的模型 / 想自建 TAB 服务 | [TAB 补全](./tab.md) |
| 端口、代理、外部 API、定价、开机启动 | [系统设置](./settings.md) |
| 报错信息看不懂 | [报错排查](./troubleshooting.md) |
| 能否和官方账号混用、数据在哪 | [常见问题](./faq.md) |
| 哪些 Cursor 版本和功能验证过？ | [兼容性](./compatibility.md) |
| 这个 fork 改了什么，和其它 fork 怎么比？ | [这个 fork 改了什么](./why-this-fork.md) |
| 上游还有哪些没关的 issue？ | [上游 issue 快照](./upstream-issues.md) |

## 版本与升级

本文档随仓库 `main` 分支维护，描述当前实现。安装包与更新日志见 [GitHub Releases](https://github.com/dengfuping/cursor-byok/releases)。1.0.3 及更早版本的更新检查仍指向已归档的上游仓库，需要先[手动升级一次](./install.md#从旧版本升级)；从 1.0.4 起，更新检查指向本仓库。
