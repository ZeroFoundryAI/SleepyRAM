# Contributing to SleepyRAM

## Try one tool

[Add your result to the compatibility thread](https://github.com/ZeroFoundryAI/SleepyRAM/issues/2). A successful test helps too. Include the SleepyRAM version, client and server versions, idle setting, what you asked the tool to do and whether it finished after waking up.

## Report a bug

[Open an issue](https://github.com/ZeroFoundryAI/SleepyRAM/issues/new) with the smallest example that reproduces the problem. Describe what you expected and what happened. If you can reproduce it with the [test server](tests/sleepy_fixtures/fake_server.py), include the steps.

Keep private settings, credentials, personal folders and raw logs out of public reports. For a security concern, use the repository's private reporting option if available. Otherwise ask the maintainer for a private channel without posting sensitive details.

## Send a change

1. Fork the repository and create a branch from `main`. Keep each pull request focused on one change.
2. For a behavior change, add a test that reproduces the original problem. Use temporary settings and a test server. [Windows build instructions](desktop/README.md#build-from-source) · [Python tests](PYTHON.md#verify)
3. If you change how a server sleeps or wakes, check both implementations. [Run the session tests](docs/session-holds.md) and describe which checks you ran.
4. Review your staged files and commit identity for personal details. Keep local configurations, executables, logs and credentials out of the change. Follow the [release privacy checks](AGENTS.md) when preparing release files.
5. Explain the user-visible change and how you tested it. Include relevant documentation updates.
