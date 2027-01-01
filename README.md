<img align="right" width="155" src="desktop/ui/assets/idle.webp" alt="Sleeping SleepyRAM chip in a red nightcap">

# SleepyRAM

You ask your coding agent to read one file. An hour later, the file server is still sitting in memory. SleepyRAM lets that server shut down between requests and starts it again the next time you need it.

[**Download SleepyRAM.exe for Windows x64**](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe) · [**Full source and scripts**](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM-full-source.zip) · [Release notes and checksums](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest)

In the v0.1.2 benchmark, we started **54 Node.js MCP file servers** on one Windows PC. One kept reading code. SleepyRAM let the other 53 sleep. Median private memory for those process trees fell from **4,077.02 MiB to 247.26 MiB**, including the gateways. That’s **93.9%** less, a difference of **3.74 GiB** in this workload. Getting all 53 back took **7.89 seconds** with six reads in flight at a time.

[First connection](#try-it-with-one-tool) · [Results](#how-much-memory-does-it-save) · [Auto and game focus](#automatic-regulation) · [Ask your agent](#ask-your-agent-with-sleepyram) · [Job queue](#try-a-queue) · [Worker pool](#interchangeable-workers) · [Restore](#undo-a-connection) · [Build and test](#verify)

Available since v0.1.1 · [ask your current agent with `/sleepyram`](#ask-your-agent-with-sleepyram). You can use the read-only MCP connection or copy a snapshot into any chat.

## What changed in v0.1.4

- SleepyRAM waits up to 15 minutes for the next page of a live list. Use [`--cursor-ttl`](docs/session-holds.md) to change that limit separately from normal idle time. If the cursor expires, start again from page one.
- A cooperating server can [ask to stay awake](docs/session-holds.md#experimental-notification-for-server-authors) before opening a session and release that hold after cleanup, even if the original call was cancelled.

## What changed in v0.1.3

- You can [resume Local Auto at sign-in](#sign-in-and-performance-history) with a Windows shortcut. **Stop Auto** keeps it off the next time you sign in.
- **Controls** can record local performance totals and open the log folder. Recording starts off. You can stop it while keeping Auto running.
- The dashboard skips expired heartbeat files before opening them. With 74 old records and one current record, the median status check took 31 ms, down from 56 ms on the same PC. [See the comparison and the new 54-server run](BENCHMARK.md#v013).

**Upgrading** · In the old dashboard, choose **Stop Auto**, wait for **Offline**, then close the dashboard and widget. Save the new executable in a stable folder and update any shortcuts. Open it and choose **Start local** if you use Auto. Existing gateway commands keep their installed copies.

## What changed in v0.1.2

- A tool that selects an older supported MCP version can now sleep after the handshake. If the selected version or capabilities change on wake, the gateway blocks waiting calls before delivery.
- The local controller returns control to scripts that capture output. A clean shutdown continues to show **Offline** after the heartbeat ages.
- Python gateway migration preserves stateful flags, project scopes, idle timers and tool arguments. You can preview a whole profile with `SleepyRAM.exe migrate --agent claude-code --all`. Review the scan before adding `--yes`. Existing connections keep their current processes until the agent reconnects.
- A stateful tool can list a compatible cached catalog before first use. After it starts, the worker stays connected for the session.

## Where’s the code?

| If you want to… | Start here |
|---|---|
| Build or launch SleepyRAM | [Build instructions](desktop/README.md#build-from-source), [Build Desktop.cmd](Build%20Desktop.cmd), [Launch.cmd](Launch.cmd) |
| Read the Rust app | [Source folder](desktop/src/), [entry point](desktop/src/main.rs), [desktop and widget](desktop/src/desktop.rs), [controls](desktop/src/controls.rs) |
| Inspect the MCP implementation | [Gateway](desktop/src/gateway.rs), [worker pool](desktop/src/gateway/pool.rs), [capacity server](desktop/src/agent.rs) |
| Run the tests or try a worker | [Rust tests](desktop/tests/), [example](desktop/examples/text_worker.rs), [Windows workflow](.github/workflows/windows.yml) |
| Repeat the 54- and eight-server tests | [Setup and scripts](scripts/), [benchmark](scripts/benchmark_files.py), [54 servers](docs/files-54-v0.1.2.json), [eight servers](docs/files-v0.1.2.json) |
| Use the earlier Python edition | [Python guide](PYTHON.md), [engine](pcguvnah/), [gateway](pcguvnah/sleepy/), [CLI](sleepyram/), [tests](tests/) |

The [original Python guide](PYTHON.md) is still here, including the launcher, game controls and Blender instructions. The full ZIP includes the portable file benchmark. Choose `SleepyRAM-source.zip` if you only want to build the Windows app. GitHub’s automatic tag archives contain the original tagged tree.

## Try it with one tool

The unsigned Windows executable includes the Rust dashboard, widget, gateway and local controller. You can run it without installing Python, Rust or Node. Keep the runtimes your own tools use.

SleepyRAM works with local Model Context Protocol (MCP) servers that your agent starts as child processes and talks to over standard input and output. Start with a tool that can restart without losing anything, such as a read-only filesystem server.

1. Ask your agent to read a small file you already have permission to read. Check the answer so you have a baseline. Close the agent.
2. Open **SleepyRAM.exe → Connect tools → Scan this PC**. The scan reads known configuration files. It doesn’t start the listed servers.
3. Find that one server. Check the executable, arguments and selected agent. Choose **1 min** for a quick test. You can also choose 5, 10 or 30 minutes. The default is 10.
4. Choose **Connect**, or **Upgrade** for a recognized older launcher. Confirm the change. SleepyRAM backs up the settings file and points that entry at a stable local copy of the app.
5. Reopen the agent. Ask it to read the same file through that tool. In **Activity**, watch the server finish its work and go idle.
6. Leave the agent open. Once the server sleeps, ask for a different line from another file. Check that the agent actually calls the tool, returns the right text and wakes only that server.

If the agent answers from its own conversation history, you haven’t tested a wake. Ask for a fresh tool call and check the activity row.

The [client definitions](desktop/src/agents.json) include Claude Code, Claude Desktop, Codex, Cursor, VS Code, GitHub Copilot CLI, Gemini CLI, Cline, Zed and others. Support depends on the configuration format. Some entries require manual setup. A scan can only find tools you’ve already configured in a supported location.

### Which connections should stay direct?

| What the tool needs | How to connect it |
|---|---|
| A fresh process can do the next request using its arguments and configuration | Try the ordinary gateway. Each server keeps its own launch command. |
| A browser tab, signed-in session, transaction, subscription or unfinished background task | Keep the direct connection. Restarting could lose work. |
| A remote HTTP endpoint | Leave it with your client. There’s no local server process here to put to sleep. |
| Concurrent, independent calls to identical copies of a custom program | Check the [worker contract](desktop/README.md#worker-contract) before considering a pool. |

## How the sleeping works

The agent talks to a small gateway. The gateway starts the real server when needed. When that server goes to sleep, its process exits. Anything it held only in memory goes with it.

| What you do | What happens |
|---|---|
| Connect for the first time | The gateway learns the server’s handshake and tool catalog. It may have to start the server for discovery. |
| Reopen a compatible session | The gateway can answer discovery from the saved catalog while the server sleeps. |
| Call a tool | The gateway starts that server if necessary, forwards the request and returns the result. Subsequent calls can reuse the running process. |
| Finish working | The server stays warm for the idle interval. The gateway remains available after the server exits. |
| Use a session that needs a live connection | The gateway keeps the server connected. Some handshakes, subscriptions, [live pagination cursors and server holds](docs/session-holds.md) prevent sleeping. |

**Activity** lets you tell the difference. *Working* means a request is in progress. *Idle* means the server is still in memory. *Connected* means the session needs to stay live. A sleeping server can still appear in your agent’s tool list.

If you’re about to make several calls, select **15 min** on an eligible running server. Wait for the gateway to acknowledge the hold. Choose **Release** to end it early. **Nap idle servers** skips busy, held and continuously connected servers, along with anything used in the last minute.

## How much memory does it save?

### One server reading, the rest idle

In the v0.1.2 benchmark, we started **54 Node.js MCP file servers** on one Windows PC. One kept reading code. SleepyRAM let the other 53 sleep. Median private memory for those process trees fell from **4,077.02 MiB to 247.26 MiB**, including the gateways. That’s **93.9%** less, a difference of **3.74 GiB** in this workload. Getting all 53 back took **7.89 seconds** with six reads in flight at a time.

| Server instances | Direct | SleepyRAM | Reduction | All idle servers reply, already running | All reply after sleep |
|---|---:|---:|---:|---:|---:|
| 54 | 4,077.02 MiB | 247.26 MiB | 93.9% | 32.8 ms | 7.89 s |
| 8 | 673.18 MiB | 170.52 MiB | 74.7% | 5.0 ms | 0.74 s |

The 54-server test ran three pairs with a 20-second idle timer and up to six concurrent requests. The eight-server test ran five pairs with a five-second timer and requested all seven returning servers together. The default idle timer is ten minutes. Each instance ran the same read-only MCP filesystem package. The tests used eight source trees, with the larger test cycling through them.

All **20,826 reads** in the larger test and **11,430 reads** in the smaller one matched the source files. With all 54 loaded, private memory went from 5,901.36 to 5,248.04 MiB. With all eight loaded it went from 874.20 to 889.49 MiB. The gateways add overhead while everything is active. The measurements exclude the dashboard, driver and unrelated programs. They describe one PC and two workloads. They do not set a server limit or predict savings for every tool.

[Whole-PC observations, mixed tools and queue results](docs/workstation.md) · [Method and older results](BENCHMARK.md) · [Verify the gateway changes](docs/live-gateway-checks.md) · [Repeat both tests](scripts/README.md)

The dashboard reports resident working set for managed child processes. The table measures private memory across process trees. Those counters cover different things. **Test results** in the app replays the [earlier Python comparison](docs/python-benchmark.md) with synthetic tools.

## The Guvnah engine

The gateway handles sleep and wake on its own. Guvnah adds optional controls for what else is competing for your PC. You can leave Auto off and still use the gateway.

| Where to look | What you can do |
|---|---|
| Activity | See which servers are working, check their memory use and hold a server awake. |
| Controls | Start or stop Auto, review a job plan, choose a focus mode and set the view that opens on double-click. |
| This PC | Inspect processes, CPU, RAM, disk and network activity, plus available NVIDIA readings. |
| Compare jobs | Run six repeatable vector jobs and check the outputs. Expect CPU activity during the comparison. |
| Test results | Replay the recorded comparison without connecting your tools. |

### Desktop widget

Switch to **2 × 2 view** to see sleeping and awake counts, resources and Auto together. Select a count to see which servers it includes. **Widget** opens a separate monitor you can pin while you work. Under **Controls**, choose **Wide**, **2 × 2** or **Widget** for your next launch.

## Automatic regulation

Choose **Start local** in **Controls**. On a fresh installation Auto starts off. The saved setting tells you what you selected. The live heartbeat tells you whether the controller is running. If the heartbeat is missing, start it again.

The controller checks the foreground program about every 40 ms and available memory once a second. It recognizes common games, creative apps and meetings. It can ask Windows to lower the priority of eligible background workers and ask idle servers to sleep early after three low-memory samples.

| Focus control | When to use it |
|---|---|
| **Manual** | Lower managed server priority while you work on something else. |
| **Window** | Select it, then switch to the app within five seconds. The selection applies while that process owns the foreground. |
| **Game** | Switch to the game within five seconds. Game focus gives the foreground task more memory headroom. |
| **Clear** | Remove the manual selection and return to automatic detection. |
| **Stop Auto** | Stop the controller. The connected tools keep their own idle timers. |

### Game

The low-memory threshold rises from 2 GiB available to 4 GiB in game focus. If you switch away from the selected game, the controller reassesses the new foreground window. Windows can decline a priority change.

Frame statistics require a supported Intel PresentMon 3.3 setup. GPU readings depend on driver support. The file-server test above measures memory and response times. It tells you nothing about frame rates in a particular game.

### What changes on the PC

SleepyRAM keeps settings, versioned executables, backups, catalogs and status files under `%LOCALAPPDATA%\SleepyRAM` or an existing legacy `PCGuvnah\sleepy` folder. A backup may contain credentials. Keep it out of bug reports and public repositories.

Auto can keep running after you close the dashboard. Choose **Stop Auto** to end it, or sign out of Windows. Your connected tools and jobs still have their usual permissions and network access.

### Sign-in and performance history

1. Open SleepyRAM and select **Controls**, then **Start local**. Wait for **Online**.
2. To resume automatically, press **Win + R**, enter `shell:startup` and choose **New**, then **Shortcut** in that folder. Browse to your saved executable. Append a space and `--resume-local` after the closing quote in the target. Name it **SleepyRAM Local Auto**.
3. Double-click the shortcut to test it. A second launch leaves the existing controller running. The shortcut only resumes saved Local Auto. It leaves Off and Auto + Codex alone.
4. To disable sign-in launch, remove that shortcut. **Stop Auto** also prevents a restart until you choose **Start local** again.

Under **Controls**, use **Enable logging**, **Open logs** or **Stop logging**. The CSV shows minimum free memory, peak CPU use, protected and low-memory samples, nap requests, priority adjustments and gateway counts. Blank fields mean a reading was unavailable. A nap request alone cannot confirm that a server went to sleep. The equivalent commands are `history on`, `history off` and `history status`. Logging defaults to off. While Local Auto is running, it writes aggregate counters on start and about once a minute. Seven files rotate by UTC weekday in `control/history`. A weekday's file is replaced the next time that weekday is recorded on a different date. Stopping logging leaves the previous files in place.

### Undo a connection

Close the agent. Open **Connect tools**, scan again and choose **Restore** for the server. Reopen the agent and repeat the original read. Restore puts back the direct command and arguments. Formatting and comments may change, so keep the original backup.

Restore every managed entry before removing local copies of SleepyRAM. Deleting the download alone leaves the agent pointing to its installed gateway.

## Try a queue

Use a queue when you have several local commands to run and want to leave room for the app you’re using. A plan is a JSON array of 1 to 128 jobs, under 256 KiB in total. Each command runs with your Windows permissions. Read every argument before you approve a plan.

Here’s a small test that uses SleepyRAM itself. Open PowerShell in the folder with the EXE. This creates a new `sleepyram-demo.json` without overwriting an existing file, then previews the two jobs.

```powershell
$exe = (Resolve-Path .\SleepyRAM.exe).Path
$jobs = @(
    @{ argv = @($exe, '--help'); threads = 1; ram = 128 }
    @{ argv = @($exe, 'capacity'); threads = 1; ram = 128; foreground = $true }
)
ConvertTo-Json -InputObject $jobs -Depth 4 |
    Out-File .\sleepyram-demo.json -Encoding utf8 -NoClobber -ErrorAction Stop
.\SleepyRAM.exe plan .\sleepyram-demo.json | Out-String
```

The preview should put the capacity check first because it requests foreground priority. To run the plan, go to **Controls → Job queue → Review plan**, select the JSON and check the commands. Choose **Run reviewed jobs**. Keep the window open until the queue finishes. **Stop queue** prevents new launches and lets running programs finish.

| Field | What it does | Default |
|---|---|---|
| `argv` | An array of strings. Start with an absolute drive path to an existing local `.exe`, then give each argument its own entry. SleepyRAM launches it without a shell. | Required |
| `threads` | CPU slots requested. The child also receives thread limits for supported numerical libraries. | 1 |
| `ram` | Estimated RAM in MiB. | 256 |
| `vram` | Estimated video memory in MiB. Zero skips GPU checks. | 0 |
| `foreground` | Give the job first consideration and normal Windows priority. | false |
| `exclusive_gpu` | Wait for other managed GPU jobs to finish and keep new ones waiting while this job runs. Requires positive `vram`. | false |
| `category` | Use `index`, `render`, `compile`, `inference` or `other` for local peak estimates. | other |

Interactive scheduling reserves 2 GiB and checks CPU demand. If a job requests GPU memory and the NVIDIA readings are missing, the job waits. Resource estimates help decide when to launch a program. The program can still use more than its estimate.

From the command line, `plan FILE` previews and `plan FILE --apply` runs the jobs. Add `--mode batch` for a 1 GiB reserve or `--learn` to remember local category peaks. Only add `--apply` after reviewing the plan.

## Optional interfaces

### Ask your agent with `/sleepyram`

**New in v0.1.1.** Use the new executable for this connection. The original v0.1.0 uses a different one-time advisor.

Use `/sleepyram` to ask the agent you’re already working with whether a job fits on this PC. SleepyRAM takes a fresh local sample. Your current agent reads the figures and gives you a recommendation. No separate Codex login is required.

| Your agent supports | How to ask |
|---|---|
| MCP prompts | Add the connection below. Choose **sleepyram** from the agent’s prompt menu. Some clients show `/sleepyram`, others prefix the server name. |
| MCP tools only | Ask “Use the sleepyram tool to check whether I can run a four-thread job with 4096 MiB RAM. Explain the answer without changing anything.” |
| Custom Markdown commands | Register the [command template](desktop/sleepyram.md) as `sleepyram` in your client and connect the MCP server. |
| Ordinary chat | In SleepyRAM, open **This PC → /sleepyram**, review the snapshot, then choose **Copy for agent**. Paste it into your chat. |

For advice alone, add a local stdio connection with the full path to the new EXE as the command and `["advice-mcp"]` as its arguments. This connection exposes one read-only prompt and one read-only tool. It rejects requests to reserve resources, change server state or unload models. If you already use the full `mcp` connection with the new EXE, it includes the same prompt and tool.

Try a custom budget from PowerShell in the folder containing the new EXE.

```powershell
.\SleepyRAM.exe /sleepyram --threads 4 --ram 4096 --vram 0 | Out-String
```

The result is a request you can review and paste. The older `advise` command now prints the same plain text instead of calling a provider. Update scripts that expected a JSON decision. The defaults are two threads, 1,024 MiB RAM and zero VRAM. The MCP arguments are `threads`, `ram_mib` and `vram_mib`. A missing GPU reading means unknown. Take another sample if the workload changes.

SleepyRAM supplies aggregate CPU, RAM and available GPU readings plus your estimates. It leaves out file paths, process names, IDs and credentials. Your agent’s data policy applies when you share the request. The app doesn’t execute the reply.

### Automatic advice

**Auto + Codex** is a separate opt-in background feature. It uses your signed-in Codex CLI during sustained pressure, including while the dashboard is closed. Automatic advice is limited to six attempts per day, at least 15 minutes apart. Choose **Start local** for local decisions or **Stop Auto** to end automatic requests. [Privacy](PRIVACY.md).

### Let an agent check capacity

To give a trusted MCP client access to SleepyRAM’s resource tools, add a separate stdio server. Set its command to the absolute path of `SleepyRAM.exe` and its argument list to `["mcp"]`. You can use this connection without changing how the agent launches its other servers.

| Tool | What the agent can do |
|---|---|
| `sleepyram` | Prepare a read-only resource check for the current agent. Added in v0.1.1. |
| `capacity_snapshot` | Check available resources, including a 200 ms CPU sample. |
| `request_resources` | Ask for CPU slots, RAM and optional VRAM for up to 300 seconds. |
| `renew_resources` | Extend a reservation before it expires. |
| `release_resources` | Give the reservation back as soon as the job finishes. |
| `my_tool_servers` | Inspect the calling agent’s managed tool servers. |
| `sleep_tool_servers` | Request a nap for eligible idle servers belonging to that agent. |
| `keep_tool_server_awake` | Set a timed hold for one of its servers. Send zero seconds to release it. |
| `free_vram` | Request an unload from local Ollama and ComfyUI. This requires the explicit `--allow-unload` server option. |

A typical job checks capacity, requests a short reservation, renews it only if needed and releases it on completion. A reservation coordinates participating jobs. Other applications can still consume the same resources. Unloading a model can interrupt work, so leave that option off unless you intend to allow it.

### Interchangeable workers

Sometimes the bottleneck is a line of requests waiting for one busy process. If any copy of a program can safely answer any request, one client can use a pool of up to eight copies. Ordinary **Connect** never turns this on.

For example, counting words in text supplied by the caller works with any copy of the [offline example](desktop/examples/text_worker.rs). A browser tab you opened on worker one won’t exist on worker two. Keep account-specific operations, writes, transactions, leases and anything with session history out of a pool.

Build the example from the `desktop` source directory with `cargo build --locked --release --example text_worker`. The following shows the argument order. Replace `WORKER_EXE` with the absolute path to the resulting `text_worker.exe`. In your MCP client, enter each argument separately.

```text
SleepyRAM.exe worker-pool --name offline --workers 3 --tools count_words,measure_text --idle 60 --timeout 30 -- WORKER_EXE
```

The pool starts one worker to verify the declared capabilities and approved tool names. It starts more as concurrent calls arrive. Each new or reawakened copy must match the first handshake and full catalog. A mismatch closes the pool to further work. A dispatched call is never retried automatically.

Each pool belongs to one client and one reviewed command. Workers get separate working directories and a minimal environment. **They still have the launching Windows account’s access.** A worker can claim to be stateless and still touch files or the network. Review its code and permissions before trusting the declaration. Restart the pool if the program, dependencies or permissions change.

In a separate v0.1.0 synthetic test of compute, compression and disk work, three pooled workers finished warm batches of 12 requests in a median **569 ms**, versus **935 ms** for three separate gateways on the previous native build. The first single echo after sleep took **223 ms** pooled versus **179 ms** separate. That extra verification costs time. [Worker requirements and limits](desktop/README.md#opt-in-pool-for-interchangeable-workers) · [Comparison details](BENCHMARK.md#optional-worker-pool)

## Troubleshooting

| What you see | What to check |
|---|---|
| The server never goes to sleep | Look for a hold, a current request or a connected session. Background calls can keep resetting the idle timer. |
| The first call after a break is slow | The server has to start again. Pick a longer idle interval, hold it awake during a burst or restore the direct connection. |
| The tool list is stale after an update | Review the server command first. `refresh --agent ID --server NAME --yes` launches that managed server to learn its catalog again. |
| Auto is saved but nothing changes | Check the live controller heartbeat. Choose **Start local** and confirm that the selected window owns the foreground. |
| A queue appears stuck | Check the requested RAM, thread count, GPU readings and any exclusive GPU job already running. |
| A command prints nothing in PowerShell | Pipe the output through `Out-String`. The Windows app is a GUI executable. |

## Verify

To check a download, use PowerShell in the folder containing the file. Compare the result with the hash on the [matching release](https://github.com/ZeroFoundryAI/SleepyRAM/releases/tag/v0.1.4).

```powershell
Get-FileHash .\SleepyRAM.exe -Algorithm SHA256
```

The v0.1.4 Windows executable has SHA-256 `3c2ba8f8a96f661ae7e997a2bf94eeea004663b6528811ab8ebfa1f1d9c7bab1`.

The v0.1.2 and v0.1.4 downloads were rebuilt to remove local compiler paths. Use the SHA256SUMS on each release page for current downloads. The original v0.1.2 executable used for the earlier file-server tests has SHA-256 `f219912bcd7f0fa22784fab42adf3144219e719675e7e7fc1dce1cf7114b7cb8`.

To build on Windows x64, install Python 3.10 or later for the release privacy check, stable Rust for the MSVC target, Visual Studio C++ build tools and the Windows SDK. Run [Build Desktop.cmd](Build%20Desktop.cmd) in the project root. The first build fetches locked dependencies. The resulting EXE sits beside [Launch.cmd](Launch.cmd).

```powershell
cargo test --release --locked --manifest-path desktop/Cargo.toml --target x86_64-pc-windows-msvc
.\SleepyRAM.exe --self-test | Out-String
$LASTEXITCODE
```

The hidden self-test returns zero on success. To explore with synthetic rows and system actions disabled, launch `SleepyRAM.exe --demo`. Add `--grid` or `--widget` to try the smaller views.

### Earlier Python edition

If you came here for the original Python instructions, the [complete guide](PYTHON.md) is still available. Use the commands for your edition. The Windows executable has its own [build and controls reference](desktop/README.md).

| In the Python edition | Where to go |
|---|---|
| Set up the Python launcher and dashboard | [Windows setup](PYTHON.md#start-on-windows) · [Engine](pcguvnah/) · [CLI](sleepyram/) |
| Understand how the original controller follows a window or a game | [Automatic regulation](PYTHON.md#automatic-regulation) · [Game](PYTHON.md#game) · [What changes on the PC](PYTHON.md#what-changes-on-the-pc) |
| Run the original example plan | [Queue instructions](PYTHON.md#try-a-queue) · [Example JSON](examples/demo.json) |
| Connect Python MCP or try the Blender CUDA comparison | [Other integrations](PYTHON.md#other-integrations) · [Benchmark instructions](docs/python-benchmark.md) |
| Reproduce the Python checks | [Verification commands](PYTHON.md#verify) · [Test suite](tests/) |

[GNU GPL version 3 only](LICENSE) · [Bundled font license](desktop/ui/assets/OFL.txt)
