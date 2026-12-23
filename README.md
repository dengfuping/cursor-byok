<div align="center">

# cursor-byok

cursor-byok is a local implementation of Cursor's backend.

[Documentation](https://dengfuping.github.io/cursor-byok/en/) · [Download](https://github.com/dengfuping/cursor-byok/releases/latest) · [Report an Issue](https://github.com/dengfuping/cursor-byok/issues) · [中文版本说明](./README-CN.md)

[![Release](https://img.shields.io/github/v/release/dengfuping/cursor-byok?style=flat-square)](https://github.com/dengfuping/cursor-byok/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/dengfuping/cursor-byok/total?style=flat-square)](https://github.com/dengfuping/cursor-byok/releases)
[![License](https://img.shields.io/github/license/dengfuping/cursor-byok?style=flat-square)](./LICENSE)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey?style=flat-square)](https://github.com/dengfuping/cursor-byok/releases/latest)

</div>

**Maintained fork.** The original [leookun/cursor-byok](https://github.com/leookun/cursor-byok) repository is archived and no longer ships fixes or releases. This repository is the maintained continuation: downloads, documentation, issues and updates live here. If you run 1.0.3 or older, [upgrade once manually](https://dengfuping.github.io/cursor-byok/en/install#upgrading-from-an-older-version); automatic updates from this repository start at 1.0.4.

**What this fork adds.** v1.1.0 implements Cursor's new RunInference path end to end and keeps the legacy path working. See [Compatibility](https://dengfuping.github.io/cursor-byok/en/compatibility) for what was actually verified, and [What this fork changes](https://dengfuping.github.io/cursor-byok/en/why-this-fork) for the changes since upstream was archived.

> This is an independent community fork. It is not affiliated with Cursor and is not an official successor to the archived upstream.

![Connect cursor-byok to a wide range of model APIs](./images/en-brand-1.png)

![cursor-byok dashboard](./images/en-home-1.png)

## About

cursor-byok is an open-source local model gateway for Cursor. It runs a service on your machine that connects Cursor to the model APIs you configure, routes model requests through your own providers, and preserves Cursor Agent capabilities such as tool calling, Skills, and MCP.

You can connect OpenAI- and Anthropic-compatible services, customize endpoints, model IDs, API keys, and request parameters, and use model channels beyond the options built into the platform.

> [!IMPORTANT]
> cursor-byok is free and open source, but the model APIs you connect may charge for usage. This is an independent project and is not affiliated with or endorsed by Cursor or its developers.

## Features

- **Bring your own model channels:** Configure the endpoint, credentials, model ID and generation parameters for each channel.
- **Three API protocols:** Use OpenAI Responses, OpenAI Chat Completions, or Anthropic Messages, or send a complete request URL verbatim.
- **Model management:** Add, duplicate, edit and reorder models, group them by provider or type, run batch connectivity tests, and import models from an older config.
- **Connectivity tests:** Check time to first token, generation speed, total duration and output tokens, and inspect the raw provider response.
- **Usage overview:** See call success and failure counts, cache hit rate, token breakdown, estimated value and token usage history.
- **Call history:** Inspect each LLM or official Cursor call, including request, response stream and Cursor trace when detailed logging is on.
- **Agent workflows:** Keep tool calling, Skills, MCP, and multi-turn conversations available.
- **TAB completion:** Choose the signed-in account's official TAB service or a self-hosted TAB server.
- **Plugins and external API:** Manage built-in Codex, Grok and Google account plugins, and let local apps call configured models, plugin models included, through the external API.
- **Cross-platform:** Run on macOS, Windows, and Linux.

## Quick Start

1. Download the latest build for your platform from [GitHub Releases](https://github.com/dengfuping/cursor-byok/releases/latest).
2. Launch cursor-byok and open **Cursor** in the sidebar. Click **Initialize CA**, then click **Open terminal** in the **Install local CA** dialog and paste the copied authorization command into the terminal. After it succeeds, return to the app and click the refresh button.
3. Click **Add model** on the **Cursor** page, fill in the server address, API key and model name, then click **Save and test**.
4. Once the test passes, enable **Enable Cursor takeover**. The sidebar then shows **Taken over**; keep cursor-byok running.
5. Quit Cursor completely (not just its window), reopen it, start a new conversation and select your model in the model list.

> [!TIP]
> Quit and restart Cursor after the first setup or a Cursor upgrade, then start a new conversation. Conversations opened before the change do not pick up the new connection. With a custom model, select it in the model list instead of **Auto**.

## Documentation

Installation, model channels, usage records, TAB, settings and troubleshooting are documented at **https://dengfuping.github.io/cursor-byok/en/** (中文: [dengfuping.github.io/cursor-byok](https://dengfuping.github.io/cursor-byok/)). The sources live in [`docs/`](./docs) and ship with the same release as the app.

## Model Management

Every model config is an independent upstream channel: you choose its type, request protocol, endpoint, credentials, context window and generation parameters.

| Model family | Model type | Request protocol |
| --- | --- | --- |
| Claude models | Anthropic | Messages API |
| GPT / OpenAI models | OpenAI | **Responses API** |
| Other OpenAI-compatible services | OpenAI | Chat Completions API |

Prefer the Responses API for GPT models: Chat Completions may skip prompt caching, which costs speed and money. Use Chat Completions only when the upstream does not support Responses.

**Model type** selects the request and response format. **Request protocol** only decides how the standard endpoint path is appended to the server address. Tick **Use complete request URL** to send the address exactly as entered. **Fetch models** reads the upstream model list; you can also type an ID.

The context window defaults to 1M when left empty; a value you enter becomes the model's default Context option in Cursor. Set reasoning effort for OpenAI models, or thinking effort and a thinking budget for Anthropic models. Custom headers and extra parameters are JSON objects, and only fields the provider documents should go in them. For all fields and grouping behavior, see [Model channels](https://dengfuping.github.io/cursor-byok/en/models).

![cursor-byok model settings](./images/en-model-1.png)

## Usage and Call History

**Overview** summarizes the local LLM call history: cache hit rate, call counts, token usage and its breakdown, estimated value, a usage trend chart and a yearly token calendar. Use the time range presets or **Custom** to filter by time and model.

**Call history** lists individual LLM and official Cursor calls with latency, token counts, status and error details. Open a call to view its information, request, response stream and Cursor trace. The request and response tabs need **Detailed mode**, enabled under **System settings → Call observability**; by default only timing, status and usage are saved. See [Usage and call history](https://dengfuping.github.io/cursor-byok/en/usage).

## TAB Service

Cursor's tab completion is served by a separate TAB service, not by your model channels. **System settings → TAB settings** offers two modes:

- **Direct:** connect to the official TAB service of the signed-in Cursor account. Use this when the account has official quota.
- **Custom:** deploy [`cursor-tab-server`](https://github.com/dengfuping/cursor-byok/tree/archive/v0.0.49/cursor-tab-server) yourself, then fill in its address.

Restart Cursor and start a new conversation after changing the mode.

## Using Alongside Your Cursor Account

Sign in to Cursor with your own account. Official quota and your own channels can be used side by side:

- Official models use your Cursor subscription; custom models are billed by your upstream provider.
- **Auto** routes to official models only and never selects a custom model on its own.
- Plugins, codebase indexing and other Cursor features keep working.

If an older build created a fake account for you, sign out of it and sign in with your own account.

## How It Works

```text
Cursor client
    │
    │ Agent requests and tool results
    ▼
cursor-byok local service
    │
    │ OpenAI- / Anthropic-compatible requests
    ▼
Your model API
```

cursor-byok handles protocol adaptation, model request forwarding, tool-call coordination, and conversation state on your machine. API keys and application settings are stored locally; requests are still sent to the model provider you configure.

## Why This Project

Many Agent products bundle their tool capabilities with a fixed set of models, subscriptions, and billing options, leaving users limited to the channels offered by the platform.

cursor-byok is built to return model choice to the user. Developers can make full use of the APIs and credits they already have, choose the models and providers that fit their needs, and self-host related services when required.

## Project Structure

```text
cursor-byok/
├── apps/
│   └── desktop/
│       ├── src/
│       │   ├── features/ # Overview, call history, models, plugins, settings
│       │   ├── shell/    # Window frame and page layout
│       │   ├── shared/   # UI, virtual lists, state, API and platform access
│       │   ├── i18n/     # Localization runtime and locale catalogs
│       │   └── styles/   # Global theme and typography tokens
│       └── src-tauri/    # Tauri desktop lifecycle
├── server/
│   ├── src/
│   │   ├── api/       # Cursor Connect routes and local management API
│   │   ├── control/   # Management API
│   │   ├── cursor/    # Cursor protocol adaptation
│   │   ├── local_app/ # Local CA, account and proxy integration
│   │   ├── model/     # Aggregated domain model
│   │   ├── plugin/    # Plugin runtime and built-in plugins
│   │   ├── provider/  # Model provider adapters
│   │   ├── run/       # Generic agent runtime and internal ports
│   │   ├── search/    # Web and Semble search integration
│   │   └── store/     # SQLite repositories
│   ├── migrations/    # SQLite schema
│   ├── plugins/       # Built-in Codex, Grok and Google account plugins
│   ├── prompt/        # Cursor prompt assets
│   └── tests/         # Cross-module behavior tests
├── crates/
│   └── semble-core/   # Local code index and search core
├── protocols/
│   └── cursor/        # Cursor protocol definitions
├── support/           # Protocol extraction, capture and benchmark tooling
├── docs/              # Chinese and English user guide (VitePress)
├── images/            # README images
├── Cargo.toml         # Rust workspace
└── Makefile           # Development, check and build commands
```

## Local Development

### Requirements

- Rust toolchain and Cargo
- Node.js and npm
- Tauri 2 system build dependencies
- Docker (only for building the Docker image)

### Install dependencies

```bash
npm --prefix apps/desktop install
npm --prefix docs install
```

### Start development

```bash
make dev-web       # start the desktop frontend
make dev-desktop   # start the Tauri desktop app
npm --prefix docs run dev  # start the docs site
```

### Check and build

```bash
make check                 # format, lint, tests and frontend build checks
make build-web             # desktop frontend
make build-server          # Rust local service
make build-desktop         # Tauri desktop installer
make build-docker          # Docker image
```

## Roadmap

The project will continue to improve model compatibility, Agent tooling, local runtime stability, and the self-hosting experience while exploring support for more IDE, chat, and Agent workflows.

## Community and Support

- [GitHub Issues](https://github.com/dengfuping/cursor-byok/issues)
- [GitHub Discussions](https://github.com/dengfuping/cursor-byok/discussions) — setup questions, ideas and compatibility reports
- [Security policy](./SECURITY.md) — report vulnerabilities privately

## Development and Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](./CONTRIBUTING.md), [AGENTS.md](./AGENTS.md) for the architecture and communication conventions, and the [Makefile](./Makefile) for the check, development, and build commands.

## Contributors

<a href="https://github.com/dengfuping/cursor-byok/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=dengfuping/cursor-byok" />
</a>

## License

This project is open source under the [MIT License](./LICENSE).
