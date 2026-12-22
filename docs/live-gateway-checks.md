# Windows gateway checks for v0.1.2

The release build was tested with 21 Rust tests, two standalone protocol and launcher checks and the original five paired file workloads. The SHA-256 digest for the measured executable is `f219912bcd7f0fa22784fab42adf3144219e719675e7e7fc1dce1cf7114b7cb8`.

| Median across five pairs | Direct | SleepyRAM |
|---|---:|---:|
| Eight servers loaded, private MiB | 874.20 | 889.49 |
| One active, seven idle, private MiB | 673.18 | 170.52 |
| Seven parallel requests, last response | 5.04 ms | 735.21 ms |

Each half of each pair verified 1,143 reads, for 11,430 total. The median private memory of the measured process trees was 74.7% lower with seven idle. With all eight loaded the gateways added memory and a cold wake took longer. This is a single-machine result. The [raw measurements](files-v0.1.2.json) include all samples. See [how to repeat the benchmark](../scripts/README.md).

The following checks use temporary Windows profiles. The second command requires a local Python interpreter for the fixture.

```powershell
cargo test --release --locked --manifest-path desktop/Cargo.toml
python -B scripts/check_gateway.py desktop/target/release/SleepyRAM.exe
```

The standalone check offers a newer MCP version to a server that selects a known older one. It changes the version or capabilities on the next startup, then checks that a queued request never reached the changed worker. It also captures output while starting the local regulator and checks shutdown immediately and after the heartbeat freshness interval.
