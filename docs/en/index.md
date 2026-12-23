# cursor-byok guide

cursor-byok is a local model gateway for Cursor. It runs a service on your machine, forwards the Agent requests Cursor emits to the model APIs you configure, and keeps tool calling, Skills, MCP and multi-turn conversations working.

- Your API keys, model configs and conversation data stay on this machine
- Supports OpenAI Responses, OpenAI Chat Completions and Anthropic Messages
- Coexists with your Cursor account: official quota and your own channels switch freely

::: tip Maintained fork
This repository is the maintained fork of [leookun/cursor-byok](https://github.com/leookun/cursor-byok). Upstream is archived and receives no fixes or releases; downloads, documentation and issue tracking live here.
:::

::: warning Independent project
This project is not affiliated with Cursor or its developers. The model APIs you connect may charge for usage.
:::

## Five-minute setup

1. **Install** the build for your platform from [GitHub Releases](https://github.com/dengfuping/cursor-byok/releases/latest).
2. **Initialize the local CA**: open **Cursor** in the sidebar, click **Initialize CA**, then run the authorization command in a terminal. When it succeeds, click **I have initialized, refresh**. See [Install](./install.md).
3. **Add a model** on the **Cursor** page: click **Add model**, enter the server address, API key and model name, then click **Save and test**.
4. **Enable takeover** once the test passes: turn on **Enable Cursor takeover**.
5. **Restart Cursor** completely (quit the process, not just the window), open a new conversation and pick your model.

::: tip Do not pick Auto
Auto only routes to Cursor's official models. Without official quota you must select your own model manually.
:::

## Where to go next

| Your question | Read |
| --- | --- |
| Setup fails, CA won't authorize, model missing in Cursor | [Install](./install.md) |
| Which protocol to pick, what each field means | [Model channels](./models.md) |
| How do I see usage, calls and detailed requests? | [Usage and call history](./usage.md) |
| How do I configure plugins and authorize accounts? | [Plugins](./plugins.md) |
| TAB completion ignores my models, or you want to self-host | [TAB completion](./tab.md) |
| Ports, proxy, external API, pricing, startup | [Settings](./settings.md) |
| An error message you cannot read | [Troubleshooting](./troubleshooting.md) |
| Mixing with official quota, where data lives | [FAQ](./faq.md) |
| Which Cursor versions and features are verified? | [Compatibility](./compatibility.md) |
| What changed in this fork, and how does it compare with the other forks? | [What this fork changes](./why-this-fork.md) |
| Which upstream issues are still open? | [Upstream issue snapshot](./upstream-issues.md) |

## Version and upgrades

This guide follows the repository's `main` branch and describes the current implementation. Installers and release notes are on [GitHub Releases](https://github.com/dengfuping/cursor-byok/releases). Builds 1.0.3 and older still check the archived upstream for updates; [upgrade once manually](./install.md#upgrading-from-an-older-version). From 1.0.4 onward, updates come from this repository.
