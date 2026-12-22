# Repeat the file workload on Windows

The [published results](../docs/files-results.json) came from the Windows executable in [v0.1.0](https://github.com/ZeroFoundryAI/SleepyRAM/releases/tag/v0.1.0). This optional test harness is a portable copy of the measurement script. SleepyRAM runs without it.

You need Windows x64, Node 24 with npm, Python 3.12 or later, and Cargo. Use an ordinary terminal in the repository root. Download SleepyRAM.exe there or supply another path to a trusted build. Cargo fetches the locked Rust packages whose source code we used as test data. You do not have to compile them.

```powershell
cargo fetch --locked --manifest-path desktop/Cargo.toml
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
