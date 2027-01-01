# Repeat the file workload on Windows

The [earlier results](../docs/files-v0.1.1.json) came from the Windows executable in [v0.1.1](https://github.com/ZeroFoundryAI/SleepyRAM/releases/tag/v0.1.1). This optional test harness is a portable copy of the measurement script. SleepyRAM runs without it.

You need Windows x64, Node 24 with npm, Python 3.12 or later, and Cargo. Use an ordinary terminal in the repository root. Download SleepyRAM.exe there or supply another path to a trusted build. Cargo fetches the locked Rust packages whose source code we used as test data. You do not have to compile them.

```powershell
cargo fetch --locked --manifest-path desktop/Cargo.toml
# The original workload uses fixed text samples from these older source trees.
cargo info egui@0.31.1
cargo info epaint@0.31.1
cargo info serde_json@1.0.150
cargo info syn@2.0.117
python -m venv .venv
.venv\Scripts\python.exe -m pip install psutil==7.2.2
npm ci --prefix scripts --ignore-scripts --no-fund --no-audit
.venv\Scripts\python.exe scripts/benchmark_files.py --exe .\SleepyRAM.exe --out my-results.json --pairs 5
```

Start with `--pairs 1` for a shorter check. Use a new output filename each time. If your registry is elsewhere, pass `--cargo-home PATH`.

The script starts eight read-only filesystem servers on disposable copies of Rust sources. Allow a few minutes and at least 2 GiB of free memory. It never connects to your agent. First all eight read files. One keeps handling five reads every 50 milliseconds while the rest sit idle. We sample the server trees at 7, 8 and 9 seconds, then ask the other seven for a file at the same time. Every response must match the original text. The output contains aggregate measurements and a source fingerprint.

Compare each condition’s median of the per-run `median_mib` values. Check the cost of waking the other seven in `seven_wake_s`. For the all-active phase, look at `all_active.private_mib`. See [the test notes](../BENCHMARK.md) for the distinction between the active burst and selective load.

## Build and test the program

- [Build Desktop.cmd](../Build%20Desktop.cmd) produces the Windows EXE with the Rust MSVC toolchain and Windows SDK.
- [Launch.cmd](../Launch.cmd) runs the EXE or builds it if missing.
- [Windows automation](../.github/workflows/windows.yml) builds and tests the desktop app.

```powershell
cargo test --manifest-path desktop/Cargo.toml --locked --release --target x86_64-pc-windows-msvc
```

For the earlier Python commands and code, see [the Python guide](../PYTHON.md), [the original engine](../pcguvnah/) and [its test suite](../tests/).

## Compare two versions

To repeat the [matched release check](../docs/paired-versions.json), put the two verified Windows executables in separate directories. Use the same setup above, then run this from the repository root.

```powershell
.venv\Scripts\python.exe scripts/benchmark_files.py --exe .\v0.1.1\SleepyRAM.exe --compare-exe .\v0.1.0\SleepyRAM.exe --out paired.json --pairs 3
```

Both conditions use managed connections. The first pair starts with the baseline and the order alternates. The JSON identifies each EXE by SHA-256 and each run by build. This timing mode records the live server count after the last reply in `servers_after_wake`. The first active server can time out while waiting for the other seven. Check this field before claiming all eight were live together. The ordinary direct comparison requires eight live servers at that point. Both modes verify every read and the active process counts before the wake.


## 54 instances

Use the v0.1.2 executable and the same setup above. This test starts 54 separate Node processes and may use over 6 GiB while loading. Allow ample headroom. The script checks available memory during startup and sampling and stops the test if it observes less than 4 GiB free.

```powershell
.venv\Scripts\python.exe scripts/benchmark_files.py --exe .\SleepyRAM.exe --servers 54 --pairs 3 --out scale.json
```

See the [method](../BENCHMARK.md) and [raw results](../docs/files-54-v0.1.2.json). The 54-instance harness uses a 20-second idle timer, cycles eight source trees and caps concurrency at six. The `remaining_wake_s` field measures the whole returning group.
## v0.1.3 checks

Use the tools above and keep each Windows build in a separate folder. Run these commands from the repository root. The history check uses only Python's standard library and a temporary profile. Allow about 75 seconds for the second CSV row and the restart checks.

```powershell
python -B scripts/check_history.py .\v013\SleepyRAM.exe
python -B scripts/check_gateway.py .\v013\SleepyRAM.exe
.venv\Scripts\python.exe scripts/benchmark_files.py --exe .\v013\SleepyRAM.exe --compare-exe .\v012\SleepyRAM.exe --out paired-8.json --pairs 3 --servers 8
.venv\Scripts\python.exe scripts/benchmark_files.py --exe .\v013\SleepyRAM.exe --out scale-54.json --pairs 1 --servers 54
```
