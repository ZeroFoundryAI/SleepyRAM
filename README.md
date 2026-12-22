<img align="right" width="155" src="desktop/ui/assets/idle.webp" alt="Sleeping SleepyRAM chip in a red nightcap">

# SleepyRAM

Your coding agent can keep a file server running long after you finish reading a file. SleepyRAM lets that server sleep. When your agent asks for another file, SleepyRAM starts it again.

[**Download SleepyRAM.exe for Windows x64**](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe) · [Release notes and checksums](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest) · [**Full source and scripts**](https://github.com/ZeroFoundryAI/SleepyRAM/releases/download/v0.1.0/SleepyRAM-full-source.zip)

One unsigned Windows executable runs the dashboard, widget, gateway and local controls. You don’t need Python or Rust to run SleepyRAM. Your own tools still need whatever normally runs them.

## Where’s the code?

| If you want to… | Start here |
|---|---|
| Build or launch SleepyRAM | [Build instructions](desktop/README.md#build-from-source), [Build Desktop.cmd](Build%20Desktop.cmd), [Launch.cmd](Launch.cmd) |
| Read the Rust app | [Source folder](desktop/src/), [entry point](desktop/src/main.rs), [desktop and widget](desktop/src/desktop.rs), [controls](desktop/src/controls.rs) |
| Inspect the MCP implementation | [Gateway](desktop/src/gateway.rs), [worker pool](desktop/src/gateway/pool.rs), [capacity server](desktop/src/agent.rs) |
| Run the tests or try a worker | [Rust tests](desktop/tests/), [example](desktop/examples/text_worker.rs), [Windows workflow](.github/workflows/windows.yml) |
| Repeat the eight-server workload | [Setup and scripts](scripts/), [benchmark](scripts/benchmark_files.py), [raw results](docs/files-results.json) |
| Use the earlier Python edition | [Python guide](PYTHON.md), [engine](pcguvnah/), [gateway](pcguvnah/sleepy/), [CLI](sleepyram/), [tests](tests/) |

## Try it with one tool

1. Open SleepyRAM. Close the agent whose settings you want to change.
2. Choose **Connect tools**, then **Scan this PC**. Pick a local MCP server you trust to restart, such as a read-only file tool. Leave browser sessions, ongoing jobs and servers that hold state connected directly.
3. Review the command and idle time. Choose **Connect** or **Upgrade**, then confirm. SleepyRAM backs up the settings and keeps a copy of itself in local app data.
4. Reopen your agent and ask it to read a file. Watch the server in **Activity**. Once it goes idle, ask for another file.

The default idle time is ten minutes. You can hold a server awake for 15 minutes. To undo a connection, close the agent, scan again and choose **Restore** for that server.

## How much memory does it save?

We ran eight real MCP filesystem servers on Windows. All eight read source code, then one handled 1,000 more reads while the other seven had no work.

| Median private memory | Direct | With SleepyRAM |
|---|---:|---:|
| All eight working, sampled after a burst | 874.27 MiB | 888.22 MiB |
| One reading, seven idle | 674.78 MiB | 171.24 MiB |

That’s **74.6% less memory during the one-server workload**. Keeping all eight busy cost about 14 MiB extra. When we called the other seven together again, their replies took 1.09 seconds with SleepyRAM and about 6 ms when already running.

These are the server process trees, including gateways. We shortened the idle timer to five seconds. [Read the five paired trials and the tradeoffs](BENCHMARK.md).

## What you can do

- Check what’s working, idle or asleep in the full dashboard. Switch to the compact 2 × 2 view or pin a separate 2 × 2 widget.
- Choose **Local Auto** to respond to memory pressure. The app shows the saved setting and the live controller heartbeat separately. Auto starts off.
- Run a reviewed local job queue or use the built-in MCP server for capacity checks and short resource reservations.
- For a custom server with independent, interchangeable workers, try the [optional worker pool](desktop/README.md#opt-in-pool-for-interchangeable-workers). It requires explicit setup. Ordinary connections use the standard gateway.

See [controls and setup](desktop/README.md), [local data and privacy](PRIVACY.md) or the [earlier Python edition](PYTHON.md). The Windows app’s built-in test replay is labeled with the older Python measurements. The figures above come from this Windows release.

GPL-3.0-only · [License](LICENSE)
