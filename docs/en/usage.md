# Usage and call history

**Overview** summarizes local LLM calls; **Call history** lists every call and opens its details.

## Overview

Use the time range buttons at the top (**Last hour**, **Last calendar day**, **Last 10 minutes**, **Last week**, **Last month**), or open **Custom** to set a start and end time, pick **Last 4 hours** or **Last 24 hours** under **Quick time ranges**, and filter by model. Click **Apply** when you are done.

| Metric | Meaning |
| --- | --- |
| Cache hit rate | The default formula is cache read / (cache read + non-cached input). The help tip also shows the variant that counts cache creation. |
| LLM calls | Total calls plus successful and failed counts. Calls still in progress are not counted. |
| Token usage | Total requests include prompt and model output. Prompt tokens split into non-cached input, cache read and cache write. |
| Estimated value | Calculated from the prices in **System settings → Token pricing**. It is an estimate, not a bill. |

The page also shows a token usage chart for the selected range and a token usage calendar for the past year.

## Call history

**Call history** lists each LLM or official Cursor call with status, display name, time, model name, reasoning effort, call type, route, duration, token usage, message and tool counts, error details and IDs.

Click **View details** at the end of a row to open these tabs:

- **Call information**: route, upstream address, final request address, timing and token summary.
- **Request**: request headers and body.
- **Response stream**: response chunks and raw stream content.
- **Cursor tracing**: the Cursor Trace request, artifacts and status.

The **Request**, **Response stream** and **Cursor tracing** tabs need detailed records. By default only timing, status and usage are saved. Enable **Detailed mode** under **System settings → Call observability** to store complete requests and streamed responses for new calls.

## Clearing records

Under **System settings → Storage management** you can choose:

- **Only clear detailed records**: delete requests, responses and trace attachments, keeping call summaries, metrics and configuration.
- **Clear all statistics**: delete all call summaries, detailed content and trace records.

Clearing cannot be undone. Model configs, the CA and application settings are not affected. See [Settings](./settings.md).
