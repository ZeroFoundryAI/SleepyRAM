# SleepyRAM on Windows x64

For the wider system measurements, see [Windows activity, simultaneous tool use, state retention, queue cost and resource controls](docs/workstation.md). The file tests below measure a single workload.

## v0.2.0

On one Windows PC, we ran 54 copies of the read-only filesystem server (2.5.0, Node 24.14.1) directly and through the Windows app. We alternated which setup ran first across three pairs. Each run kept one server reading while the others went idle. SleepyRAM used a 20-second timer. We then requested files from the other 53 servers with up to six requests in flight. All 20,826 reads matched their source files.

| Median across three runs per setup | Direct | SleepyRAM |
| --- | ---: | ---: |
| Private memory including gateways, one server active | 4,348 MB | 265 MB |
| Elapsed time for the other 53 servers to answer | 0.05 s | 6.56 s |

The difference was 4.08 GB (93.9%). These are decimal units. The timing covers all 53 replies together. Your results depend on the tools you run and how often they sit idle.

The session replay in the README uses a separate simulation with 54 lightweight test servers. That test measured 562 MB before sleep and 232 MB with 12 servers still awake. The database example was a separate local check.

## v0.1.4

This version adds [checks for live lists and open sessions](docs/live-gateway-checks.md#v014). The 93.9% figure comes from the three paired runs on [v0.1.2](#v012). The one-minute history in the app records available system memory. It cannot tell you how much memory a specific tool would have used if it had stayed open.

## v0.1.3

**Status checks.** We replayed the ages of 74 expired heartbeat files alongside one live test record. Across 31 alternating pairs after two warm-ups, median command time including process startup fell from 56.44 ms to 31.03 ms. Both builds showed only the live row. This measures one Windows PC with stale records. [Timings](docs/status-v0.1.3.json)

**Eight servers.** Three pairs compared the managed builds on the same file reads. With one busy server and seven asleep, median private memory was 170.39 MiB on v0.1.2 and 170.21 MiB on v0.1.3. The seven returned in 0.86 s and 0.85 s respectively. All 6,858 reads matched. These differences are small compared with the variation between runs. [Paired results](docs/paired-v0.1.3.json)

**54 servers.** In one additional direct versus managed pair, private memory with one busy server measured 4,081.59 MiB direct and 247.35 MiB with v0.1.3. The 53 returning servers took 36 ms when already running and 6.88 s after sleep, with up to six simultaneous requests. All 6,942 reads matched. This single run checks that the earlier behavior still works. The three-pair benchmark below remains the basis for the published savings figure. [Raw results](docs/files-54-v0.1.3.json)

These runs measure the server process trees on one PC. They exclude the dashboard and Local Auto. Your savings depend on how many restartable tools actually sit idle. [Repeat the tests](scripts/README.md#v013-checks)

## v0.1.2

### One server reading, the rest idle

We started **54 Node.js MCP file servers** on one Windows PC. One kept reading code. SleepyRAM let the other 53 sleep. Median private memory for those process trees fell from **4,077.02 MiB to 247.26 MiB**, including the gateways. That’s **93.9%** less, a difference of **3.74 GiB** in this workload. Getting all 53 back took **7.89 seconds** with six reads in flight at a time.

| Server instances | Direct | SleepyRAM | Reduction | All idle servers reply, already running | All reply after sleep |
|---|---:|---:|---:|---:|---:|
| 54 | 4,077.02 MiB | 247.26 MiB | 93.9% | 32.8 ms | 7.89 s |
| 8 | 673.18 MiB | 170.52 MiB | 74.7% | 5.0 ms | 0.74 s |

The 54-server test ran three pairs with a 20-second idle timer and up to six concurrent requests. The eight-server test ran five pairs with a five-second timer and requested all seven returning servers together. The default idle timer is ten minutes. Each instance ran the same read-only MCP filesystem package. The tests used eight source trees, with the larger test cycling through them.

All **20,826 reads** in the larger test and **11,430 reads** in the smaller one matched the source files. With all 54 loaded, private memory went from 5,901.36 to 5,248.04 MiB. With all eight loaded it went from 874.20 to 889.49 MiB. The gateways add overhead while everything is active. The measurements exclude the dashboard, driver and unrelated programs. They describe one PC and two workloads. They do not set a server limit or predict savings for every tool.

The driver warms each catalog once. It reads one file on each instance, issues 16 rounds of reads across all instances, and verifies the live process count. One instance then serves 2,500 reads in the larger test or 1,000 in the smaller test. For the larger workload the samples are taken 22, 23 and 24 seconds into that phase. For the smaller one they are taken at 7, 8 and 9 seconds. Each row records the median of those three measurements. The table uses the median across rows for each configuration. The last step verifies every returning reply and counts all running Node servers. Pair order alternates.

The first attempt at the third 54-server pair stopped during the managed run when available memory fell below 4 GiB. We repeated both sides. The raw file retains the unpaired direct row under `excluded`. Only complete pairs count toward the table and read totals.

[54-server rows](docs/files-54-v0.1.2.json) · [Eight-server rows](docs/files-v0.1.2.json) · [Gateway checks](docs/live-gateway-checks.md) · [Repeat the tests](scripts/README.md)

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

## Compare releases

One Windows PC, 54 file servers, one active, a 20-second idle timer and up to six returning requests in flight. Memory includes the gateways. Times cover all 53 returning replies. Values below use decimal MB, rounded to the nearest MB.

| Release | Pairs | Direct MB | Managed MB | Already running | After sleep |
| --- | ---: | ---: | ---: | ---: | ---: |
| [v0.1.2](#v012) | 3 | 4,275 | 259 | 0.033 s | 7.89 s |
| [v0.1.3](#v013) | 1 | 4,280 | 259 | 0.036 s | 6.88 s |
| [v0.2.0](#v020) | 3 | 4,348 | 265 | 0.05 s | 6.56 s |

Three-pair rows are medians. The single pair is a spot check. These tests ran at different times, so the differences cannot establish a version speedup. v0.1.4 reused earlier memory results and has no independent row. For a useful comparison on your PC, alternate run order, use the same tools and input, and verify every answer.
