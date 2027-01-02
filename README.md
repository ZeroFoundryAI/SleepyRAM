![SleepyRAM. Put idle MCP servers to sleep. Windows x64 by Zero Foundry.](docs/media/sleepyram.png)

<p align="center">
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/ZeroFoundryAI/SleepyRAM?style=flat-square&amp;labelColor=0B4953&amp;color=53E0CF&amp;label=release"></a>
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases"><img alt="Release asset downloads" src="https://img.shields.io/github/downloads/ZeroFoundryAI/SleepyRAM/total?style=flat-square&amp;labelColor=0B4953&amp;color=53E0CF&amp;label=asset%20downloads"></a>
</p>

**4,348 MB down to 265 MB in our Windows test.** We ran 54 copies of a local MCP file server. One kept reading while SleepyRAM put the other 53 to sleep. Getting all 53 to answer again took 6.56 seconds, compared with 0.05 seconds when already running. [See the test and its limits](BENCHMARK.md#v020).

SleepyRAM keeps your tools listed and starts each server again on demand. The default idle timer is ten minutes. Start with a tool that can safely restart.

**Did SleepyRAM help?** Click **Star** at the top of this repository to save it for later.

[Check compatibility](docs/compatibility.md) · [Compare versions](BENCHMARK.md#compare-releases) · [Share your results](https://github.com/ZeroFoundryAI/SleepyRAM/issues/new?template=memory-report.yml)

<p align="center">
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe"><img src="docs/media/windows.png" width="262" alt="Download SleepyRAM.exe for Windows x64"></a><br>
  Free · Windows x64 · <a href="#verify">Verify download</a><br>
  <a href="desktop/README.md#update-the-windows-app">Upgrade</a> · <a href="CHANGELOG.md">Release notes</a> · <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM-full-source.zip">Source code</a>
</p>

## Watch a tool sleep and wake

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/sleep-wake-summary.gif">
  <source media="(max-width: 600px)" srcset="docs/media/sleep-wake-phone.gif">
  <img src="docs/media/sleep-wake.gif" alt="The test tool uses 10.2 MB, drops to 0 MB after five idle seconds, and uses 10.3 MB on the next call. SleepyRAM stays connected.">
</picture>

For this [Windows test](docs/live-gateway-checks.md#sleep-and-wake-replay), we set the timer to five seconds. The tool released 10.2 MB, then woke up to answer the next call.

## How much memory does it save?

**4.08 GB in our Windows test.** We ran 54 local file servers on one PC. One kept reading files while the other 53 sat idle. Here's what happened with SleepyRAM v0.2.0.

| 54 file servers | Without SleepyRAM | With SleepyRAM |
| --- | ---: | ---: |
| Memory with one server busy | 4,348 MB | **265 MB** |
| Time for all 53 idle servers to reply again | 0.05 s | 6.56 s |

The first call takes longer when a server has to start again. If all your tools stay busy, you may save nothing. In an [earlier eight-server test](BENCHMARK.md#v012), SleepyRAM used about 16 MB more.

[How we measured it](BENCHMARK.md#v020) · [Earlier results](BENCHMARK.md#v013)

## What's new in v0.2.0?

### See what's keeping a tool awake

![SleepyRAM Activity dashboard in demo mode. Five servers are asleep while the others are handling a request, protecting a session or waiting for the next page.](docs/media/activity.png)

The **Activity** tab shows what each server is doing and how much RAM it uses. In this demo, the browser has an open session and Git still has another page of results. Both stay awake, even if you click **Nap idle servers**.

| When you connect a tool | Choose |
| --- | --- |
| The server can tell SleepyRAM when it's safe to restart | **Automatic** |
| You've checked that the tool can restart between calls | **On demand** |
| You need the same session, such as an SSH tunnel | **Keep connected** |

SleepyRAM also checks for open network connections before it puts a tool to sleep. If a tool crashes during a request, check whether it finished before you try again. SleepyRAM won't repeat the request on its own. [See how session protection works](docs/session-holds.md).

### What happens during a nap?

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/session-summary.png">
  <img src="docs/media/session-replay.gif" alt="Test replay. Of 54 simulated servers, 42 sleep and 12 stay awake. Memory drops from 562 MB to 232 MB. A separate database test shows a session staying open until cleanup.">
</picture>

In this simulation, 42 servers went to sleep and 12 stayed awake to finish work. Memory fell from 562 MB to 232 MB. The second half shows a separate local database test.

## Try it with one tool

Start with a read-only file server your agent already uses. Keep remote tools connected directly. Do the same for browser tabs, signed-in sessions and unfinished jobs that a restart could interrupt.

1. Ask your agent to read a small file. Check the answer, then close the agent.
2. Open [SleepyRAM](#verify) and choose **Connect tools → Scan this PC**. Scanning reads settings without starting any tools.
3. Check the agent and server name. Choose **1 min** for this test, then **Connect → On demand**. Confirm only if the tool can restart safely. SleepyRAM backs up the settings first.
4. Reopen the agent and read the file again. Watch **Activity** until the tool goes to sleep.
5. Ask the agent to read a different file through that tool. Watch it wake up and check the answer.

You can leave Auto off. To undo the change, close the agent, scan again and choose **Restore** for that server. Restart the agent.

SleepyRAM works with local MCP servers your agent runs over standard input and output (stdio). You can use it with Claude Code, Codex, Cursor, Gemini CLI and VS Code. Setup varies by client. [Check your client](docs/agents.md) or [see which tools to leave alone](GUIDE.md#which-connections-should-stay-direct).

## Verify

This Windows build is unsigned. You can check the file against the SHA-256 checksum published with this release.

Download [SleepyRAM.exe](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe) and open PowerShell in the folder where you saved it. Run this before opening the app.

```powershell
Get-FileHash .\SleepyRAM.exe -Algorithm SHA256
```

Compare the entire result with the `SleepyRAM.exe` line in [SHA256SUMS](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SHA256SUMS) for that release. If they differ, leave the file closed and get a fresh copy from [GitHub Releases](https://github.com/ZeroFoundryAI/SleepyRAM/releases).

We replaced the original v0.1.2 and v0.1.4 Windows files to remove local build paths. The version numbers stayed the same. [Check an older copy](GUIDE.md#verify) and [update the copy your tools use](desktop/README.md#update-the-windows-app).

Local Auto works offline. You choose whether to record performance history. Settings backups can contain credentials, so keep them private. [What stays on your PC and what optional features can send](PRIVACY.md)

## Get more out of SleepyRAM

- [Start Local Auto at sign-in and view performance history](GUIDE.md#sign-in-and-performance-history)
- [Use game focus](GUIDE.md#game) or [queue local jobs](GUIDE.md#try-a-queue)
- [Ask your agent about available memory](GUIDE.md#ask-your-agent-with-sleepyram)
- [Troubleshoot a connection](GUIDE.md#troubleshooting) or [restore the original settings](GUIDE.md#undo-a-connection)
- [Build the Windows app](desktop/README.md#build-from-source) or [use the Python edition](PYTHON.md)

## Help test another tool

Did your tool wake up and finish the request? [Share your result](https://github.com/ZeroFoundryAI/SleepyRAM/issues/2) with the client, server, SleepyRAM version and what happened. Leave out private paths, logs and configuration files.

[Report a bug](https://github.com/ZeroFoundryAI/SleepyRAM/issues/new) · [Contribute a fix](CONTRIBUTING.md)

For release notifications, choose **Watch → Custom → Releases**.

[Zero Foundry](https://zerofoundry.ai/sleepyram/) · [GPL-3.0-only](LICENSE) · [Font license](desktop/ui/assets/OFL.txt)
