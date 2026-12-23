# Contributing

Thanks for helping. cursor-byok is a small, maintainer-led fork. Review is best-effort; there is no guaranteed response time.

## Before you write code

- For bugs, open an issue with the bug report form. Include the OS, cursor-byok version, Cursor version, provider protocol, steps to reproduce, and logs with secrets removed.
- For a security issue, follow [SECURITY.md](./SECURITY.md). Do not post details publicly.
- Discuss larger changes in a GitHub Discussion before coding.
- Current focus: Cursor RunInference compatibility, regressions, and documentation for that path. Feature requests are welcome as notes, but they are not a roadmap promise.

## Development

Follow the repository [README](./README.md#local-development) for prerequisites. Then run:

```sh
make check
```

For documentation changes:

```sh
npm --prefix docs run build
```

When you change a supported behavior, add or update a test and state which Cursor version you used for checking in the pull request.

## Pull requests

- Keep one PR to one concern. Explain what broke and why.
- Include a test when fixing a bug; add the evidence path to the PR.
- Fill in the pull request template (compatibility impact and verification).
- By submitting a pull request, you agree that the contribution is under the top-level MIT License.
- Maintainers may squash commits on merge and may edit the title or description for clarity.

## What not to include

Do not commit API keys, account cookies, `ca.key`, local databases, request logs, or personal prompt text. Issues, discussions, screenshots, and logs are public.
