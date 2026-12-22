# Eight file servers, one still working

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

We separately tested an opt-in pool of three interchangeable workers against three independent gateways on the previous native build. This test used a generated compute, compression and disk workload. It did not use the eight file servers.

Across 24 matched 12-request warm batches, median time was 569 ms pooled and 935 ms separate. First bursts took 791 ms and 1,059 ms across five pairs. The first single echo after sleep was slower with a pool, 223 ms versus 179 ms. The pool has to check the worker contract. Use it only when a worker explicitly supports that contract.

## Build identity

The Windows release tested here has SHA-256 `f1de48195e36f80a13cd2da2ffdb025461577c4358e3008993c5151bacb46405`. The separate-gateway comparison for the pool used `66aaa40802f78ac6fa420fdab298818dc1fa737221d87d4005b762a0dac6446d`.

[Earlier Python results](docs/python-benchmark.md)
