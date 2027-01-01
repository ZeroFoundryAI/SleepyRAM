## Keeping a live server awake between calls

The Windows and Python stdio gateways protect live pages automatically. When a list response contains a nonempty string `nextCursor`, the gateway keeps that process alive through idle timeouts and nap requests. A successful continuation consumes the cursor and protects the next one, if present. An error leaves the cursor available for retry. This covers tools, resources, resource templates and prompts. Cached discovery that already combined all pages needs no hold.

**Tradeoff.** An abandoned cursor can keep a process in memory until disconnect. The gateway tracks distinct (method, cursor) pairs, so clients sharing the same cursor share one hold. A server can still expire its own cursors. No hold protects against a crash or client disconnect.

### Experimental notification for server authors

A cooperating server can send this private SleepyRAM extension before opening a handle on a managed connection. Use a unique opaque key per live handle. Avoid secrets.

```json
{"jsonrpc":"2.0","method":"notifications/zerofoundry.ai/sleepyram/hold","params":{"key":"window-1","active":true}}
```

After cleanup, send the same notification with `active` set to `false`. Release it even if opening failed. Cancellation alone does not indicate that cleanup finished. Repeated holds for one key are idempotent. Releasing a key cannot override another key, subscription or stateful mode. Once all holds clear, normal idle behavior resumes.

Enable this only for gateways known to support it. There is no acknowledgement or standard MCP negotiation. Send it during an active call before creating state. Keep direct or stateful mode for critical sessions. The gateway limits tracking to 256 distinct keys and cursors combined, up to 4096 UTF-8 bytes each. Exceeding either bound keeps this process connected until disconnect.

Run `python -m pytest tests/test_sleepy_gateway.py -k "live_cursor or handle_survives"` with the test dependencies installed. Repeat with `SLEEPY_TEST_BINARY` set to the absolute path of a freshly built Windows executable to test both implementations.
