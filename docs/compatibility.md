# Can this tool sleep safely?

Start with a read-only tool you can restart. A local stdio connection is required. The client launches the gateway, which starts and stops the server process. Use a disposable workspace for your first check.

| Tool or workload | Evidence | What to try |
| --- | --- | --- |
| Read-only filesystem server 2.5.0, Node 24.14.1 | [Windows v0.2.0](../BENCHMARK.md#v020) verified all 20,826 file reads across three paired runs. | Try on demand. Read the same file before and after sleep. |
| Echo test server | [Windows replay](live-gateway-checks.md#sleep-and-wake-replay) answered twice on one gateway connection with a restart in between. | Use as a smoke test. The five-second timer was for testing. |
| Paginated lists and subscriptions | [v0.1.4 fixtures](live-gateway-checks.md#v014) kept the process alive for a live subscription. An expired cursor required a fresh list. | Test a second page after a pause. Check that releasing the subscription allows sleep. |
| Long-lived sessions and stateful tools | [Six-connection test](workstation.md#six-concurrent-tool-connections) checked process continuity on one PC. | Keep connected if losing the process would lose a session, transaction or unsaved work. |
| Remote HTTP servers | Outside the local stdio gateway. | Leave the connection unchanged. |

These checks cover specific workloads. A tool appearing in a client scan only means the configuration was recognized.

## Test a new server

1. Note the client, server and SleepyRAM versions. Use test data and a harmless operation with an answer you can check.
2. Run it once and record the result locally. Wait past the idle timer and check Activity. If a hold is shown, record the reason without forcing a restart.
3. Repeat the operation. Check both the answer and any state you expected to survive. Restore the original connection if either differs.
4. [Report compatibility](https://github.com/ZeroFoundryAI/SleepyRAM/issues/2) or [share memory measurements](https://github.com/ZeroFoundryAI/SleepyRAM/issues/new?template=memory-report.yml). Omit paths, credentials, logs and file contents.
