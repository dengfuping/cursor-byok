# Model channels

Each model config is an independent upstream channel with its own address, credentials, protocol and generation parameters. Cursor's model selector gains these models.

## Pick a type and protocol

| Your upstream | Model type | Request protocol |
| --- | --- | --- |
| Claude family | Anthropic | Messages API |
| GPT / OpenAI family | OpenAI | **Responses API** |
| Other OpenAI-compatible services | OpenAI | Chat Completions API |

::: tip Prefer Responses for GPT
Chat Completions can miss prompt caching, which costs both speed and money. Only fall back to it when the upstream has no Responses support.
:::

**Model type** only selects the request and response format. **Request protocol** only decides how the standard endpoint path is appended. Tick **Use complete request URL** to send the address exactly as entered, without appending or rewriting the path.

## Fields

| Field | Meaning |
| --- | --- |
| Model type | OpenAI or Anthropic |
| Request protocol | For OpenAI, Responses API or Chat Completions API |
| Server address | Base address; the app appends the standard endpoint. Tick **Use complete request URL** to provide the full URL instead |
| API key | Upstream credential, stored locally |
| Model name | The identifier the upstream accepts; type it directly or use **Fetch models** |
| Display name | Shown in Cursor only; never changes the identifier sent upstream |
| Notes | Appears in Cursor's model description |
| Context window tokens | The default Context option for the model; leave empty for 1M. Other options remain selectable in Cursor |
| Maximum output tokens | Leave empty for the default |
| Reasoning effort | For OpenAI models; the upstream default applies when not set |
| Thinking effort, thinking budget tokens | For Anthropic models; an empty budget uses adaptive thinking |
| Custom headers | JSON object; only fields the upstream documents |
| OpenAI / Anthropic extra parameters | JSON object, merged into the upstream request body |

Presets fill the model type, protocol and address in one step.

## Testing

**Test** sends a real request and reports speed, time to first token, total duration, output tokens and the raw response; open **View details** for the full result. **Save and test** saves first and then tests. **Test all** tests every model and plugin model, and **Cancel all tests** stops the batch; an in-progress model button reads **Cancel test**.

Use a model only after its test passes. On failure read the raw response first: 401/404 usually means address or key, a missing model means the model name.

## Groups

Switch the view at the top between **Default layout**, **By provider** and **By type**. In the **By provider** view, **Group settings** on a group header applies to every model in the group:

- **Group name**: the badge in Cursor's model selector; clearing it falls back to showing the server host
- **Server address**: applied to every model in the group; leave empty to keep each model's existing value
- **API key**: same rule as the server address

Group settings are currently available only in the **By provider** view.

## Ordering and duplication

Drag a model card to reorder it; **Duplicate** creates a copy. Order and config are stored locally and do not change a model's server address or generation parameters.
