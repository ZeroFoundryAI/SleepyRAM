## Keeping a live server awake between calls

The Windows and Python stdio gateways protect live pages automatically. When a list response contains a nonempty string `nextCursor`, the gateway keeps that process alive through idle timeouts and nap requests. A successful continuation consumes the cursor and protects the next one, if present. An error leaves the original deadline in place for retries. This covers tools, resources, resource templates and prompts. Cached discovery that already combined all pages needs no hold.

**Each cursor gets 15 minutes by default.** To change it, add `--cursor-ttl 300` before the gateway command's `--` separator for a five-minute limit. Supply 1 to 86400 seconds. The ordinary `--idle` setting is independent. A new page starts a fresh deadline for its next cursor. Unrelated calls do not extend it.

After the deadline the cursor stops blocking sleep. If normal idle time has already elapsed and nothing else is active, the process can sleep on the next check. Otherwise the normal idle rules still apply. A late request for a remembered expired cursor gets error `-32602`. Repeat the list request without the cursor to start over. The gateway remembers up to 256 expired entries in memory per connection and accepts a reissued cursor.

The gateway tracks distinct (method, cursor) pairs, so clients sharing the same cursor share one hold. A server can still expire its own cursors. No hold protects against a crash or client disconnect.

### Experimental notification for server authors

A cooperating server can send this private SleepyRAM extension before opening a handle on a managed connection. Use a unique opaque key per live handle. Avoid secrets.

```json
{"jsonrpc":"2.0","method":"notifications/zerofoundry.ai/sleepyram/hold","params":{"key":"window-1","active":true}}
```

After cleanup, send the same notification with `active` set to `false`. Release it even if opening failed. Cancellation alone does not indicate that cleanup finished. Repeated holds for one key are idempotent. Releasing a key cannot override another key, subscription or stateful mode. Once all holds clear, normal idle behavior resumes.

Enable this only for gateways known to support it. There is no acknowledgement or standard MCP negotiation. Send it during an active call before creating state. Keep direct or stateful mode for critical sessions. The gateway limits tracking to 256 distinct keys and cursors combined, up to 4096 UTF-8 bytes each. Exceeding either bound keeps this process connected until disconnect.

Run `python -m pytest tests/test_sleepy_gateway.py -k "cursor or handle_survives"` with the test dependencies installed. Repeat with `SLEEPY_TEST_BINARY` set to the absolute path of a freshly built Windows executable to test both implementations.
