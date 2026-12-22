# What changed on a working Windows PC?

SleepyRAM used less memory when some tools could stop, added overhead while all six were loaded and took longer to bring idle tools back. The job queue also traded speed for a lower peak. We could measure both effects in the processes doing the work. Background activity varied too much to assign a percentage of whole-PC savings to SleepyRAM.

[Per-run measurements and Windows counters](workstation-results.json) · [Separate filesystem workloads](../BENCHMARK.md)

## Whole system

Three agent applications and other desktop programs stayed open. Windows continued running unrelated work. We sampled CPU, physical and committed memory, process and thread counts, handles, cache, disk and network rates roughly twice a second. NVIDIA utilization, temperature, power and VRAM sampled once per second were carried forward for up to three seconds. The table gives medians. The JSON includes ranges and the 95th percentiles.

| Windows observations | Normal desktop, 143 samples | Mixed trial window, 335 samples |
|---|---:|---:|
| Physical memory used | 20,985.52 MiB | 21,876.50 MiB |
| Available physical memory | 11,603.46 MiB | 10,712.47 MiB |
| Committed memory | 41,373.50 MiB | 42,794.40 MiB |
| CPU busy | 32.8% | 49.9% |
| GPU busy | 6% | 6% |
| Video memory used | 3,557.50 MiB | 3,550.00 MiB |
| Processes | 555 | 583 |

The second window includes direct, older Python and Rust runs, startup, shutdown, and other activity including regression tests. These windows show operating conditions. The minimum available memory in that comparison was 7,909.57 MiB, well above the automatic low-memory threshold. We did not exhaust the machine’s memory or unload a running model.

## Six concurrent tool connections

Two agent configurations each supplied a directory lookup and a model settings read. Two additional connections read a notes board and inspected a stateful 3D tool. All operated through new local sessions. No agent conversation was replayed. We compared replies in memory, then discarded their contents.

| Median for the six trees | Direct | Original Python | Rust v0.1.2 | Corrected Python |
|---|---:|---:|---:|---:|
| Catalog ready, private MiB | 268.70 | 121.00 | 10.79 | 121.10 |
| All active, private MiB | 273.35 | 405.70 | 286.07 | 405.14 |
| One reading, private MiB | 237.95 | 165.20 | 107.95 | 229.34 |
| After resuming, private MiB | 240.19 | 387.52 | 262.00 | 383.78 |
| Time through catalog listing, ms | 1,489 | 385 | 70 | 567 |
| First six replies after listing, ms | 452 | 1,932 | 1,943 | 2,414 |
| Fourth warm batch, ms | 398 | 391 | 374 | 481 |
| Resume all six, ms | 396 | 2,075 | 1,779 | 1,862 |
| Same stateful worker through idle and resume | 3/3 | 0/3 | 3/3 | 3/3 |

Each column has three runs. The first three configurations rotated order. Each used a six-second test timeout in gateway mode, a warmed catalog, four six-way batches, 14 single directory reads spaced about half a second apart and a six-way return. Stage readings are snapshots after a 1.65-second settling interval. Memory sums private committed bytes across each distinct process in the trial trees, including gateway overhead. Tool startup time can move from listing to first use. Compare both rows.

All 396 calls in the rotated comparison matched. **Matching replies alone missed a session loss.** The legacy Python timeout stopped the 3D worker despite its stateful flag. A preliminary run stopped at that check. We repeated the full comparison and recorded continuity independently of content equality. A fresh process could return the same inspection text. The old Python memory result therefore includes dropping a worker that should have stayed alive.

The corrected Python source protects that worker through the normal timer as well as explicit sleep requests. Three subsequent runs completed 132 more calls with stable replies and process continuity. They ran separately during other activity, so timing differences from the original Python tests cannot isolate the cost of the fix. The [regression test](../tests/test_sleepy_gateway.py) checks lazy startup, process identity, explicit sleep, timeout and cleanup. The tagged Windows executable already preserved the worker.

The host application also issued three concurrent four-tool batches during the separate retest. All 12 replies repeated successfully. Wall times ranged from 9.04 to 16.75 seconds including host dispatch. These calls used the existing host integration and do not measure the Rust gateway.

## Job queue and controller

Three pairs compared launching the same three work items together with submitting them to the queue. The work used a 16 MiB block derived from Rust sources for compression, repeated hashing and word indexing. The priority job was the hash. Each job requested one thread and 192 MiB. Order alternated. All 18 outputs matched by job.

| Median | Concurrent launch | SleepyRAM queue |
|---|---:|---:|
| Sampled peak private memory, MiB | 119.93 | 93.53 |
| Time to finish the priority job | 3.52 s | 4.17 s |
| Time to finish all three | 3.61 s | 4.34 s |

We sampled the whole launch tree, including the queue process, with a 75 ms pause between scans. Short spikes can be missed. The queue started the priority job first in each run and applied the requested thread limits and Windows priority classes. Admission checks and staggered starts cost time on these short jobs.

Two independent resource sessions verified that one could renew and release its own reservation and the other could not release it. The controller declined oversized CPU, RAM and VRAM requests. The read-only advice connection returned the prompt and rejected resource changes.

Local Auto raised and restored priority on a disposable process in three cycles using an isolated profile, then reported offline. The observation windows captured **zero foreground changes**. Switching between real foreground applications, game frame times, behavior under genuine low-memory pressure and GPU rendering speed remain unmeasured by these trials.
