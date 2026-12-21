# Plugins

**Plugins** manages the built-in account plugins: Codex, Grok and Google. They let cursor-byok use the models provided by those accounts. No plugin files need to be installed by hand.

## Initialize the plugin runtime

The first visit shows **Initialize the plugin runtime first**. Click **Initialize plugins** to download and install a pinned Deno runtime.

- Initialization needs a network connection. The dialog shows download progress plus verifying and installing stages, and it can be cancelled
- If it fails, click **Reinitialize plugins**
- On an unsupported OS or CPU architecture, the page explains why and offers no initialization button

## Accounts and models

A plugin card shows whether it is configured, and its account and model counts. Click **Add account** and complete the OAuth flow: you may need to open a verification page, enter a device code, and confirm in the browser. On success the account is saved and the model catalog is synced.

- **Manage accounts**: inspect resource status and remaining quota, refresh or delete accounts; some plugins also offer actions such as a **Use reset card**
- **Model management**: click **Sync models**, then tick the models to enable. They appear on the **Cursor** page and can take part in connectivity tests and external API calls
- The **More** menu contains **Bulk import** and **Bulk export** for backing up or moving account resources
