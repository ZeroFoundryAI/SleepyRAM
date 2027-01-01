# SleepyRAM release history

[Download the Windows app](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest) · [Update an existing setup](desktop/README.md#update-the-windows-app) · [All releases](https://github.com/ZeroFoundryAI/SleepyRAM/releases)

## What changed in v0.2.0

- SleepyRAM waits when it detects a live TCP connection or listener, including an SSH tunnel. Choose [Keep connected](docs/session-holds.md#ssh-tunnels-and-other-long-lived-connections) for sessions you need to keep open.
- If a tool crashes before it replies, SleepyRAM tells your client which requests may have gone through. Check the result before trying again. SleepyRAM never retries them for you.
- Choose when a new Windows connection can sleep. Scanning leaves settings alone. Existing connections keep their saved options.
- See what’s keeping a server awake, including requests, subscriptions and unfinished pages.
- Cooperating servers can [ask for protection](docs/session-holds.md) before opening a resource. Both gateways acknowledge the request and wait for cleanup before letting the server sleep.

### Windows and dependency updates

- Find SleepyRAM on the taskbar by its mint memory chip and violet sleep cap.
- The Windows dashboard, compact view and widget use the same colors and type. The labels still tell you which tools are awake, working or asleep.
- The Windows app displays memory in decimal MB and GB. Existing automation still receives the same units as before.
- Updated the Windows JSON reader and replaced the older font and YAML readers. Existing settings still work.
- The README includes a smaller replay for phones and a still summary for readers who prefer reduced motion.

[Update the Windows app](desktop/README.md#update-the-windows-app) · [Verify the download](README.md#verify)

## What changed in v0.1.4

- **What happens between pages?** If the server gives you a bookmark for the next page, SleepyRAM gives you 15 minutes by default to use it. Each new bookmark gets a fresh timer. The hold ends when the last page arrives. If a bookmark expires, start from page one.
- **What if a cancelled request left something open?** A server that supports the [optional notification](docs/session-holds.md#experimental-notification-for-server-authors) can ask to stay awake before it opens a session. Cancellation alone cannot clear that request. The server releases it after cleanup.

[Release notes](https://github.com/ZeroFoundryAI/SleepyRAM/releases/tag/v0.1.4) · [Four behavior checks](docs/live-gateway-checks.md#v014)

### Replacement Windows downloads

We rebuilt the v0.1.2 and v0.1.4 executables to remove local compiler paths. The version numbers stayed the same. Use the current `SHA256SUMS` on the matching release page to [check your copy](README.md#verify). Replacing the dashboard alone leaves existing tool connections on their installed copies.

## What changed in v0.1.3

- You can [resume Local Auto at sign-in](GUIDE.md#sign-in-and-performance-history) with a Windows shortcut. **Stop Auto** keeps it off the next time you sign in.
- **Controls** can record local performance totals and open the log folder. Recording starts off. You can stop it while keeping Auto running.
- The dashboard skips expired heartbeat files before opening them. With 74 old records and one current record, the median status check took 31 ms, down from 56 ms on the same PC. [See the comparison and the new 54-server run](BENCHMARK.md#v013).

## What changed in v0.1.2

- A tool that selects an older supported MCP version can now sleep after the handshake. If the selected version or capabilities change on wake, the gateway blocks waiting calls before delivery.
- The local controller returns control to scripts that capture output. A clean shutdown continues to show **Offline** after the heartbeat ages.
- Python gateway migration preserves stateful flags, project scopes, idle timers and tool arguments. You can preview a whole profile with `SleepyRAM.exe migrate --agent claude-code --all`. Review the scan before adding `--yes`. Existing connections keep their current processes until the agent reconnects.
- A stateful tool can list a compatible cached catalog before first use. After it starts, the worker stays connected for the session.

## What changed in v0.1.1

The [`/sleepyram` command](GUIDE.md#ask-your-agent-with-sleepyram) lets you ask your current agent about available resources. You can use the read-only MCP connection or copy a snapshot into a chat.

## v0.1.0

[Original Windows release](https://github.com/ZeroFoundryAI/SleepyRAM/releases/tag/v0.1.0) · [File workload](BENCHMARK.md#v010-file-workload) · [Worker pool comparison](BENCHMARK.md#optional-worker-pool)
