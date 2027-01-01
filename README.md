![SleepyRAM. Put idle MCP servers to sleep. Windows x64 by Zero Foundry.](docs/media/sleepyram.png)

<p align="center">
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/ZeroFoundryAI/SleepyRAM?style=flat-square&amp;labelColor=0B4953&amp;color=53E0CF&amp;label=release"></a>
  <a href="https://www.star-history.com/#ZeroFoundryAI/SleepyRAM&amp;Date"><img alt="GitHub stars" src="https://img.shields.io/github/stars/ZeroFoundryAI/SleepyRAM?style=flat-square&amp;labelColor=0B4953&amp;color=C3B9FF&amp;label=stars"></a>
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases"><img alt="Release asset downloads" src="https://img.shields.io/github/downloads/ZeroFoundryAI/SleepyRAM/total?style=flat-square&amp;labelColor=0B4953&amp;color=53E0CF&amp;label=asset%20downloads"></a>
</p>

**SleepyRAM is a free Windows app for local MCP servers.** When your coding agent finishes reading a file, the file server can sit in memory for hours. SleepyRAM shuts it down after ten idle minutes and starts it again on the next call. Your agent keeps the tool in its list.

<p align="center">
  <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe"><img src="docs/media/windows.png" width="262" alt="Download SleepyRAM.exe for Windows x64"></a><br>
  Windows x64 · Unsigned EXE · <a href="#verify">Verify file</a><br>
  <a href="desktop/README.md#update-the-windows-app">Upgrade</a> · <a href="CHANGELOG.md">Release notes</a> · <a href="https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM-full-source.zip">Source code</a>
</p>

## Watch a tool sleep and wake

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/sleep-wake-summary.gif">
  <source media="(max-width: 600px)" srcset="docs/media/sleep-wake-phone.gif">
  <img src="docs/media/sleep-wake.gif" alt="The test tool uses 10.2 MB, drops to 0 MB after five idle seconds, and uses 10.3 MB on the next call. SleepyRAM stays connected.">
</picture>

We set the timer to five seconds for this [v0.1.4 test replay](docs/live-gateway-checks.md#sleep-and-wake-replay). The test tool used 10.2 MB. When it closed, that fell to 0 MB. The next call started a fresh copy using 10.3 MB. SleepyRAM stayed connected.

## How much memory does it save?

On one Windows PC, we ran 54 copies of the same read-only file server. One kept reading files while the other 53 sat idle. The server processes used **4.02 GB less RAM (93.9%)** with SleepyRAM. The tradeoff was the wait for the first reply from each sleeping server.

| One busy server, 53 idle | Direct | SleepyRAM |
|---|---:|---:|
| Memory including gateways | 4,275 MB | 259 MB |
| Time for all 53 to answer again | 33 ms | 7.89 s |

If your tools stay busy, you may save nothing. In a separate test with all eight servers loaded, SleepyRAM used about **16 MB more**.

[Read the v0.1.2 benchmark](BENCHMARK.md#v012) · [See the v0.1.3 repeat](BENCHMARK.md#v013) · [Check the v0.1.4 behavior tests](docs/live-gateway-checks.md#v014)

## Try it with one tool

Start with a read-only file server your agent already uses. Keep remote tools connected directly. Do the same for browser tabs, signed-in sessions and unfinished jobs that a restart could interrupt.

1. Ask your agent to read a small file. Check the answer, then close the agent.
2. Open the [verified Windows app](#verify) and choose **Connect tools → Scan this PC**. Scanning reads settings without starting any tools.
3. Check the agent and server name. Choose **1 min** for this test, then **Connect → On demand**. Confirm only if the tool can restart safely. SleepyRAM backs up the settings first.
4. Reopen the agent and read the file again. Watch **Activity** until the tool goes to sleep.
5. Ask the agent to read a different file through that tool. Watch it wake up and check the answer.

You can leave Auto off. To undo the change, close the agent, scan again and choose **Restore** for that server. Restart the agent.

SleepyRAM works with local MCP servers your agent runs over standard input and output (stdio). You can use it with Claude Code, Codex, Cursor, Gemini CLI and VS Code. Setup varies by client. [Check your client](docs/agents.md) or [see which tools to leave alone](GUIDE.md#which-connections-should-stay-direct).

## What's new in v0.2.0?

**Activity** tells you why a tool is awake. You can see when a request is running, a session is protected or a list is waiting for its next page. A manual nap respects those protections.

Choose **Automatic** to let a tool declare that it can restart safely. Choose **On demand** if you’ve checked that yourself. **Keep connected** keeps the session open until the client disconnects. If you’re unsure, cancel and leave the tool as it is. [See how each option works](docs/session-holds.md).

The Windows app has a new pixel icon with a violet sleep cap. The dashboard and widget use mint for active tools and lavender for sleeping ones. Memory readings now use MB and GB. If you already use SleepyRAM, [update the copy your tools run](desktop/README.md#update-the-windows-app).

### Session support from v0.1.4

If a tool returns a list in pages, SleepyRAM keeps your place for **15 minutes per bookmark** by default. When you reach the last page, normal sleep rules resume. If the bookmark expires, start the list again.

Tools that support [session holds](docs/session-holds.md) can also ask to stay awake until they finish cleaning up, even if you cancel the request.

## Verify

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

[Report a bug](https://github.com/ZeroFoundryAI/SleepyRAM/issues/new) · [Contribute a fix](CONTRIBUTING.md) · [Track stars](https://www.star-history.com/#ZeroFoundryAI/SleepyRAM&Date)

Use **Star** at the top of this page to save the project. To hear about new versions, choose **Watch → Custom → Releases**.

[Zero Foundry](https://zerofoundry.ai/sleepyram/) · [GPL-3.0-only](LICENSE) · [Font license](desktop/ui/assets/OFL.txt)
