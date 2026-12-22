# SleepyRAM on Windows x64

See [v0.1.2 gateway checks and file measurements](docs/live-gateway-checks.md) for the new Windows build.

## v0.1.1

We ran the same eight-server workload again on the released executable. The harness checked every reply against the same source files used in v0.1.0. All 11,430 reads matched. The idle timer was five seconds in the test and defaults to ten minutes in the app.

| Median across five paired runs | Direct | v0.1.1 |
|---|---:|---:|
| Private memory just after all eight handled a burst | 875.07 MiB | 889.25 MiB |
| Private memory with one still reading | 672.87 MiB | 170.34 MiB |
| 128 reads across all eight | 170 ms | 151 ms |
| Time until all seven returning servers replied | 9.5 ms | 1,836 ms |

The difference between the one-active medians was 502.54 MiB (74.7%). Keeping all eight active cost 14.19 MiB extra. Memory covers server trees and gateways only. The v0.1.0 section records an earlier run with its own direct baseline. Background conditions differ between runs. These figures do not establish a speed change between releases.

[All v0.1.1 trials and input fingerprint](docs/files-v0.1.1.json) · [Run the benchmark](scripts/README.md)

Tested v0.1.1 EXE SHA-256 `29d9bb97929a0dbfd8006f07be83840f72907cbec897552b23363131ba04cde1`.

## Side-by-side release check

We ran three more pairs with SleepyRAM on both sides, alternating which version ran first. Both builds used the same eight file servers, input fingerprint, five-second timer and call sequence. All 6,858 reads matched. These results are separate from the direct comparison above.

| Median across three matched pairs | v0.1.0 | v0.1.1 |
|---|---:|---:|
| Private memory just after the burst | 889.00 MiB | 889.31 MiB |
| Private memory with one active | 169.77 MiB | 171.23 MiB |
| 128 reads across all eight | 350 ms | 227 ms |
| All seven returning servers replied | 1,636 ms | 1,767 ms |

Two earlier attempts stopped on the first v0.1.0 run. Both returned the requested files but failed the final eight-process check. Neither yielded a complete pair. In a third attempt a v0.1.0 child exited during the final memory query after three completed runs. We excluded that incomplete series. We fixed the counter to check liveness without requesting private bytes after the replies. For this separate timing test we placed both executables on the same drive and recorded the final live counts instead of assuming a server would stay awake through the other replies. The post-wake counts were **8, 8, 8** on v0.1.0 and **8, 8, 8** on v0.1.1. The main direct comparison above still requires eight live servers after every wake. These small samples show how much wake times can vary on one machine. They don't establish that the command changes gateway speed.

[Paired build measurements](docs/paired-versions.json) · [Reproduction instructions](scripts/README.md)

## Agent command checks

The MCP client discovered the sleepyram prompt and tool in both modes. The advice-only server rejected direct calls to all eight control tools. The full server retained all eight existing tool schemas. Five alternating calls to each version took a median 210.27 ms on v0.1.0 and 211.63 ms on v0.1.1 for capacity_snapshot, including the 200 ms CPU sample. Two isolated sessions on v0.1.0 and v0.1.1 each reserved, renewed and released their own claim. Neither could release the other session’s claim. No claims remained.

## v0.1.0 file workload

We tested the ordinary SleepyRAM gateway against direct connections. Five times on Windows we ran the same workload both ways, alternating which went first. SleepyRAM used less private memory in the one-active phase in all five pairs.

| Phase | Direct | SleepyRAM |
|---|---:|---:|
| All eight, private memory just after 128 reads | 874.27 MiB | 888.22 MiB |
| One still reading, private memory | 674.78 MiB | 171.24 MiB |
| 128 reads across all eight | 114 ms | 108 ms |
| Seven returning servers, time until all replied | 5.5 ms | 1,089 ms |

The difference between the one-active medians was 503.54 MiB (74.6%). This is where the saving comes from. SleepyRAM leaves the busy server running and stops the seven idle processes. If you need all eight again immediately, the restarts cost time. Leave a server direct or hold it awake if that delay matters more than the memory.

## What we ran

- Windows x64, Node 24.14.1, eight independent processes running `@modelcontextprotocol/server-filesystem` 2.5.0 in read-only mode. Each served a different source tree from a real Rust package. This is a controlled local workload, with repeated reads of existing source files.
- Each condition started with one verified read per server and 16 rounds of eight simultaneous reads. We sampled the eight process trees immediately after the burst.
- We then sent five concurrent reads every 50 ms to one server for 200 rounds. We sampled private memory at 7, 8 and 9 seconds, took each run’s median, then compared the medians of the five runs. The managed side had one Node server and eight gateways at each sample. The direct side had all eight Node servers.
- We used a five-second idle timeout for the test. The app defaults to 600 seconds. We called all seven inactive servers together and timed the last response. All eight servers were running again.
- The client checked every reply against the source file. All 11,430 reads matched across ten runs. Each run had 1,143 reads, including 1,000 in the one-active phase. The count includes repeated reads. The sample excludes the dashboard, the test driver and unrelated PC processes. Background activity may affect timings.

[Run this workload](scripts/README.md) · [Full result rows, package names and input fingerprint](docs/files-results.json)

## Optional worker pool

This separate comparison used the v0.1.0 pool.

We separately tested an opt-in pool of three interchangeable workers against three independent gateways on the previous native build. This test used a generated compute, compression and disk workload. It did not use the eight file servers.

Across 24 matched 12-request warm batches, median time was 569 ms pooled and 935 ms separate. First bursts took 791 ms and 1,059 ms across five pairs. The first single echo after sleep was slower with a pool, 223 ms versus 179 ms. The pool has to check the worker contract. Use it only when a worker explicitly supports that contract.

## v0.1.0 build identity

The Windows release tested here has SHA-256 `f1de48195e36f80a13cd2da2ffdb025461577c4358e3008993c5151bacb46405`. The separate-gateway comparison for the pool used `66aaa40802f78ac6fa420fdab298818dc1fa737221d87d4005b762a0dac6446d`.

[Earlier Python results](docs/python-benchmark.md)
