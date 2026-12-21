# Settings

## Call observability

When **Detailed mode** is off, only timing, status and token usage are stored for a call. Turn it on to also store the complete request, response stream and Cursor tracing. Calls made before enabling it are not backfilled. See [Usage and call history](./usage.md).

## Port settings

| Field | Meaning |
| --- | --- |
| Proxy port | Local proxy port used by Cursor. `0` or empty picks a random port at startup; an occupied port also falls back to a new random port and is saved |
| Service port | Local management port used by the desktop frontend, same rules |

Changing either requires an app restart; the UI says so when you save.

## External API

With **Enable external API** on, local apps and plugins can call your configured models, plugin models included, using the base URL and API key. The **Base URL** shown in the UI looks like `http://127.0.0.1:<service port>/byok/v1` and serves these endpoints:

| Protocol | Endpoint |
| --- | --- |
| OpenAI Chat Completions | `/chat/completions` |
| OpenAI Responses | `/responses` |
| Anthropic Messages | `/messages` |
| Model list | `/models` |

Authenticate with `Authorization: Bearer <API key>` or `x-api-key: <API key>`. Every external request must carry that key once enabled. Keep it off when unused to reduce exposure.

## Proxy settings

| Mode | Behaviour |
| --- | --- |
| Default | Follow the system proxy |
| Custom | Your own outbound proxy address, optionally with username and password |

This affects only how cursor-byok reaches upstream model APIs, not how Cursor reaches the local service. Never point the proxy at cursor-byok itself.

## TAB settings

Controls how Cursor's TAB endpoints connect, using **Direct** or **Custom**. See [TAB completion](./tab.md).

## Commit Message Model Settings

Controls which model generates commit messages inside Cursor:

- **Generation model**: pick a configured model, or **Direct** to use Cursor's own service. Configured plugin models also appear in the list
- **Prompt settings**: edit the commit message prompt; **Restore default** returns to the current interface language's default prompt

## Token pricing

Used to estimate session cost, per **million tokens**:

| Field | Default |
| --- | --- |
| Input price | 5 |
| Output price | 25 |
| Cache read price | 0.5 |
| Cache write price | 6.25 |

Match your provider's price list, then **Save**. **Restore default** returns to the values above. Pricing only affects estimates, never actual billing.

## Application and software updates

| Field | Meaning |
| --- | --- |
| Launch at login | Start cursor-byok when you log in |
| Silent start | Start without showing the main window and keep only the tray icon |
| Show in Dock | Whether macOS shows the icon in the Dock; when off you can still open the app from the menu bar |

**Software updates** shows the current version. When an update exists, **Check for updates** offers **Download and install**. The app also checks for updates while running and notifies you.

## Legacy configuration

**Legacy configuration** reads models from the old local `~/.cursor-local-assistant-v2/config.yaml` (the same path under your home directory on Windows). **Review and import** first shows how many models the file has, how many are new and how many already exist. Import happens only after you confirm. Existing models are skipped, so importing again does not create duplicates.

## Display language and theme

**Display language** defaults to the system language; choose **简体中文**, **English** or **Português (Brasil)**. Unsupported system languages fall back to English.

**Theme** offers **Default dark** and **Default light**.

## Storage management

**Statistics** shows the number of call records and trace records. **Clear storage** offers:

- **Only clear detailed records**: delete requests, responses and trace attachments, keeping call summaries, metrics and configuration
- **Clear all statistics**: delete all call summaries, detailed content and trace records

Clearing cannot be undone. Model configs, the CA and application settings are not affected.
