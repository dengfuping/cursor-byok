# Security policy

## Supported versions

Security fixes target the latest release and the `main` branch. Older releases are provided as-is and do not receive backports.

## Report a vulnerability

Do not open a public issue. Use GitHub's private vulnerability reporting:

https://github.com/dengfuping/cursor-byok/security/advisories/new

Please include the affected cursor-byok version, Cursor version, operating system, reproduction steps, impact, and any logs. Remove API keys, the local CA private key (`ca.key`), account cookies, and conversation content before sending.

We aim to acknowledge a report within 3 working days and to give a next step within 7 working days. This is a best-effort project run by one maintainer; we do not promise a fix timeline.

## In scope

cursor-byok runs on your machine, installs a local certificate authority, and takes over Cursor's model traffic to the endpoint you configure. We care about issues such as:

- local privilege boundaries, the CA installation, and certificate handling
- proxy takeover, local ports, and local API authentication
- exposure of API keys, tokens, prompts, call history, or the local CA key in logs, files, or requests
- the update channel and release artifacts
- dependency or build issues with a plausible attack path

## Out of scope

- vulnerabilities in Cursor itself, model providers, or third-party gateways
- misuse of the tool to bypass a service's terms or access controls
- reports that require an attacker to already control your local user account or machine
- issues that require the user to paste attacker-controlled code

## If a secret leaked

Revoke the affected API key with its provider first. If a local CA key is exposed, remove the installed certificate from the system trust store, rotate the key in the app, and reinstall it. Do not include the secret in an issue or discussion.
