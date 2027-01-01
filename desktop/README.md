# SleepyRAM for Windows x64

Download [SleepyRAM.exe](https://github.com/ZeroFoundryAI/SleepyRAM/releases/latest/download/SleepyRAM.exe) and [verify it](../README.md#verify) before opening it. That single file contains the Rust gateway, setup, local controller, job queue, dashboard and widget. The native Rust interface uses egui and a software renderer with Windows GDI, with embedded artwork, fonts and numeric evidence. SleepyRAM does not need Python, Git, Node or Rust on the user's PC. Keep the runtimes required by your own tools.

## Reading the dashboard

In v0.1.5, the Windows app uses MB and GB for memory. One MB is 1,000,000 bytes. Older benchmark files and machine-readable fields with names ending in `_mib` still use 1,048,576 bytes per unit. The same amount of memory can look slightly larger in MB.

## Local Auto and history

Choose **Controls**, then **Start local** to turn on the controller. **Enable logging** records local totals about once a minute. **Open logs** shows the rotating CSV files. **Stop logging** keeps the controller running and preserves existing files. Auto and history both start off on a new PC.

For optional sign-in launch, open `shell:startup` from **Win + R** and add a shortcut to the saved EXE with `--resume-local` after the quoted executable path. This resumes only saved Local Auto. **Stop Auto** prevents sign-in launch. Remove the shortcut to disable automatic launch independently.

## First connection

1. Set up a local MCP server in your agent. Choose a stateless tool you trust to restart. Keep browser sessions, remote endpoints, untrusted projects and persistent jobs direct.
2. Close your agent. Choose **Connect tools and then Scan this PC**. Scanning reads supported configuration files and launches nothing.
3. Review one entry. Select an idle timeout and choose **Connect** or **Upgrade** for a recognized older Python launcher. Confirm the change. SleepyRAM backs up the file and uses a stable copy of this EXE under local app data.
4. Restart the agent and try one harmless request. The first compatible session learns the catalog. Later sessions can answer from the cache until a tool needs the server. Unsupported handshakes and subscriptions stay connected. A sleeping server wakes on demand.
5. To undo, close the agent, scan again, choose **Restore** for that server, and reopen the agent. This restores its direct command and arguments. Formatting and comments can change. The backup retains the original file.

## Update the Windows app

Your dashboard and your connected tools can run different copies of SleepyRAM. A connection normally points to a copy in the local `bin` folder. Downloading a new dashboard leaves that connection as it was.

1. Finish active jobs and close your coding agent. If Auto is running, choose **Stop Auto** in the old dashboard and wait for **Offline**. Close the dashboard and widget.
2. [Check the new file](../README.md#verify), save it in a folder you plan to keep and update your shortcuts. Keep `--resume-local` on the Windows sign-in shortcut if you use one.
3. Open the new app. Choose **Connect tools → Scan this PC** and check the button beside each tool you want to update.

| Button | What to do |
|---|---|
| **Restore** | For a standard connection, note your idle setting. Choose **Restore**, confirm, then scan again. Select your idle setting and choose **Connect**. SleepyRAM installs a copy of the new app for this connection. |
| **Upgrade** | This is an older Python launcher. [Review the migration steps](#upgrading-existing-python-gateways). |
| **Connect** | This tool currently launches directly. Only connect it if you want SleepyRAM to manage it. |

If you added custom options such as `--stateful` or `--cursor-ttl`, keep a private copy of the configuration. Restoring and reconnecting can drop those options. For a manually configured gateway, point its executable at the verified new file and preserve the arguments, environment and working directory. Leave disabled entries alone.

Reopen the agent and try one harmless call. Check **Activity** to see the result. If you used Local Auto, choose **Controls → Start local** and check for **Online**. Keep older copies until you have checked every connection and shortcut. [Backup locations](#local-data)

## Upgrading existing Python gateways

Close the agent before upgrading. Preview the eligible entries in one agent profile. Add `--yes` only after reviewing the scan. The two commands below do not launch the configured tools.

```powershell
.\SleepyRAM.exe scan --agent claude-code
.\SleepyRAM.exe migrate --agent claude-code --all
```

Use `migrate --agent claude-code --all --yes` to apply the preview, or select one unambiguous entry with `--server NAME` in place of `--all`. Migration preserves the existing server arguments, environment, working directory, timeout, idle interval, project scope and explicit stateful flag. A profile update retains the original in the local backups directory. Restore in the UI returns to the direct server command. To undo a migration specifically, recover the old launcher from the backup while the agent is closed, preserving any later edits.

The first connection can negotiate an older supported protocol. Later connections keep the selected version in the handshake. If that version or the advertised capabilities change on wake, queued calls fail before delivery and the agent must reconnect. A stateful session with a compatible cached catalog may defer startup until first use. Once started, its worker stays connected until the session ends. Keep custom multi-tool routers and persistent REPLs direct.

## Views and controls

- **Server activity** shows working, idle, connected and sleeping tools. Memory here is the resident working set of managed child processes. A 15-minute hold only appears as held after the gateway acknowledges it. Nap requests skip busy, held, connected and recently used servers.
- **2 × 2 view** shows sleeping and awake tools, system resources and Auto. Select a count to inspect its servers. **Widget** opens a separate pinnable monitor. **Controls** saves which view opens on double-click.
- **Local Auto** runs independently until stopped or signed out. Its saved setting and current heartbeat appear separately. Start it again if the heartbeat is missing. A fresh install defaults to off. Manual focus lowers managed server priority. Window and Game give you five seconds to switch to the target and apply while that process owns the foreground. Windows may deny a change. The controller asks eligible servers to nap after three low-memory samples below 2 GiB, or 4 GiB in game focus.
- **Run a job queue** accepts a trusted local JSON array of up to 128 jobs. Review all commands. Each item requires argv starting with an absolute path to an existing Windows executable. Optional fields are threads, ram and vram in MiB, foreground, exclusive_gpu and category. The scheduler reserves 2 GiB, checks CPU demand and prefers foreground jobs. GPU requests require readings from the system NVIDIA utility. Missing readings hold GPU work. Stop prevents additional launches. Already launched programs retain your permissions and may change files or contact services. Keep the window open through completion.
- **Test results** replays earlier Windows measurements using three synthetic tools and the original and updated Python gateways. Those values do not measure this Rust build, your applications or your whole PC.

## Tools and interoperability

- **This PC** shows a locally requested process list, disk and network rates, CPU, memory and available NVIDIA readings. Pin a trusted process, count folder entries or compare six deterministic vector jobs. The bounded comparison uses Rust threads and checks the outputs of every job.
- **Auto** can recognize common games, creative apps and meetings. It checks the foreground identity every 40 ms and memory once per second. The optional Intel PresentMon 3.3 API exposes frame statistics in game focus. Local GPU data needs a supported driver. Choose **Auto + Codex** only if you want external advice during pressure.
- **mcp** starts a nine-tool stdio resource server with a 200 ms CPU sample. It supports sleepyram, capacity_snapshot, request_resources, renew_resources, release_resources, my_tool_servers, sleep_tool_servers, keep_tool_server_awake and free_vram. Resource claims expire after at most five minutes. Boost requests are limited to the launching agent family. Model unload requires the explicit --allow-unload server flag or a confirmation in the app. It contacts Ollama and ComfyUI over loopback only.
- Use **refresh --agent ID --server NAME --yes** to launch a managed tool to refresh its catalog. **audit DIR**, **capacity**, **measure**, **focus PID**, **focus follow**, **game PID**, **game auto** and **compare --pairs 5** are local commands. **advise** is a local alias of **/sleepyram**. Since 0.1.1 it prints the request as plain text and no longer calls a provider. For a trusted plan use **plan FILE --apply** with optional **--mode batch** and **--learn** to remember local category peaks. The batch reserve is 1 GiB. Interactive mode reserves 2 GiB.

## Ask your agent with `/sleepyram`

**Available since v0.1.1.** The v0.1.0 EXE predates this command. Use the new executable for this connection.

Use `/sleepyram` to ask the agent you’re already working with whether a job fits on this PC. SleepyRAM takes a fresh local sample. Your current agent reads the figures and gives you a recommendation. No separate Codex login is required.

| Your agent supports | How to ask |
|---|---|
| MCP prompts | Add the connection below. Choose **sleepyram** from the agent’s prompt menu. Some clients show `/sleepyram`, others prefix the server name. |
| MCP tools only | Ask “Use the sleepyram tool to check whether I can run a four-thread job with 4096 MiB RAM. Explain the answer without changing anything.” |
| Custom Markdown commands | Register the [command template](sleepyram.md) as `sleepyram` in your client and connect the MCP server. |
| Ordinary chat | In SleepyRAM, open **This PC → /sleepyram**, review the snapshot, then choose **Copy for agent**. Paste it into your chat. |

For advice alone, add a local stdio connection with the full path to the new EXE as the command and `["advice-mcp"]` as its arguments. This connection exposes one read-only prompt and one read-only tool. It rejects requests to reserve resources, change server state or unload models. If you already use the full `mcp` connection with the new EXE, it includes the same prompt and tool.

Try a custom budget from PowerShell in the folder containing the new EXE.

```powershell
.\SleepyRAM.exe /sleepyram --threads 4 --ram 4096 --vram 0 | Out-String
```

The result is a request you can review and paste. The defaults are two threads, 1,024 MiB RAM and zero VRAM. The MCP arguments are `threads`, `ram_mib` and `vram_mib`. A missing GPU reading means unknown. Take another sample if the workload changes.

SleepyRAM supplies aggregate CPU, RAM and available GPU readings plus your estimates. It leaves out file paths, process names, IDs and credentials. Your agent’s data policy applies when you share the request. The app doesn’t execute the reply.

### Automatic advice

**Auto + Codex** is a separate opt-in background feature. It uses your signed-in Codex CLI during sustained pressure, including while the dashboard is closed. Automatic advice is limited to six attempts per day, at least 15 minutes apart. Choose **Start local** for local decisions or **Stop Auto** to end automatic requests. [Privacy](../PRIVACY.md).

## Opt-in pool for interchangeable workers

Use `worker-pool` only with a trusted, local, stateless MCP program that explicitly supports this contract. A pool is one client connection with one approved launch command. It never borrows an existing client or joins other configured servers. Ordinary Connect, gateway and stateful sessions keep their original behavior. The pool is an advanced command-line option. Nothing enables it automatically.

For a compatible offline program, choose the worker program by its absolute EXE path and give the client this argument pattern. Replace the uppercase placeholders with your own paths and reviewed tool names. Do not use a shell, launcher, credentials, session files or a privileged command.

```text
SleepyRAM.exe worker-pool --name offline --workers 3 --tools count_words,measure_text --idle 60 --timeout 30 -- WORKER_EXE
```

Keep the program, scripts, dependencies and permissions fixed for the life of the pool. Restart the pool after changes. Give each client its own process. The executable and explicitly passed absolute file arguments stay open for reading without write or delete sharing. Workers get an empty starting directory and temporary profile variables, a minimal Windows environment and no client authentication metadata. Empty directories are removed on exit. Worker-created persistent files are never recursively deleted.

To try the optional Rust example, run `cargo build --locked --release --example text_worker` in the desktop source directory. Use the absolute path to the resulting `text_worker.exe` as WORKER_EXE. The example counts whitespace-separated words and measures UTF-8 bytes and Unicode scalar values in supplied text. It reads no user files. In the MCP client, set the command to the new SleepyRAM executable and supply each argument separately, starting with `worker-pool`. Leave the existing SleepyRAM connection and other providers as they are.

**Trust boundary.** Workers keep the launching Windows account's access. A private working directory does not limit access to the filesystem, network or OS credentials. An incorrect or dishonest server can claim to be stateless. Only approve tools whose arguments, outputs and effects are safe on any identical replica. Exclude account-specific tools, external writes, browsers, subscriptions, resource leases, transactions and anything with history or per-session secrets. Use the ordinary dedicated connection for those tools. Never add the declaration to an existing server without auditing its behavior.

### Worker contract

The client must initialize with empty capabilities and use plain JSON-RPC messages over stdio. A worker declares these server capabilities in its initialize result.

```json
{"tools": {}, "experimental": {"ai.zerofoundry.sleepyram/stateless": true}}
```

The single-page tool list must include every exact name in `--tools`. Each selected tool must use an object input schema and explicitly declare all four annotations below. The example names describe the format and do not ship as tools.

```json
{"name":"count_words","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]},"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}
```

Each new or reawakened replica must match the first live handshake and entire catalog before receiving a call. A mismatch closes the pool to further work. The client sees only approved names. Requests with extra metadata, tasks, callbacks, dynamic catalogs and non-text content blocks are unsupported. Results may also carry structured JSON objects. The gateway never retries a dispatched call. A cancellation or timeout retires only the affected worker. Explicit cancellation removes queued calls. A connection failure can still leave uncertainty about the outcome of a running operation.

One worker starts for live verification. Additional workers start as concurrent calls arrive, up to the selected 1–8 limit. Each runs one call at a time. Idle workers stop individually. The queue admits at most 128 outstanding calls and 16 MiB of request bytes. Frames are limited to 4 MiB. The timeout includes queue time and defaults to 120 seconds. Idle defaults to 600 seconds. More processes can increase memory and cold-start time. Use the smallest pool that improves repeated concurrent work.

## Local data

The app reads known agent configuration paths only on a requested scan or confirmed change. The gateway stores tool descriptions, handshakes and heartbeats locally. SleepyRAM stores settings, backups, catalogs, requests and versioned copies under %LOCALAPPDATA%\\SleepyRAM or an existing legacy PCGuvnah\\sleepy folder. Backups can contain credentials. Keep those files private. Restore tools before removing installed copies. The optional Auto + Codex controller uses the separately installed Codex CLI only after explicit selection. It sends aggregate resource measurements and estimates. Automatic advice is limited to six attempts per day with at least 15 minutes between attempts. SleepyRAM creates no startup task or service. Agents, servers and jobs retain their own behavior.

## Build from source

On Windows x64 install Python 3.10 or later for the release privacy check, stable Rust for x86_64-pc-windows-msvc, Visual Studio C++ build tools and the Windows SDK. From the top-level source folder run **Build Desktop.cmd**. The locked build writes SleepyRAM.exe beside **Launch.cmd**. Cargo needs the locked dependencies on first build.

    cargo test --release --locked --manifest-path desktop/Cargo.toml --target x86_64-pc-windows-msvc
    SleepyRAM.exe --demo
    SleepyRAM.exe --demo --grid
    SleepyRAM.exe --demo --widget
    SleepyRAM.exe --self-test

Demo mode uses synthetic rows and blocks system actions. The hidden self-test exits with zero on success. Capture stdout through a pipe for CLI commands on this Windows GUI binary. Use scan and status for inspection. Changes require apply, restore or migrate with --agent ID --server NAME --yes. The plan FILE command previews jobs. Adding --apply runs them.

A manual Windows workflow builds artifacts. A desktop-v tag prepares a draft release with the executable, source ZIP and SHA-256 checksum. Publication is separate.

GPL-3.0-only. See LICENSE and the bundled font license in desktop/ui/assets/OFL.txt.
