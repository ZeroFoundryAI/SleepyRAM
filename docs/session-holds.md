## Choose when a tool can sleep

Scanning never starts a server. Leave an unfamiliar tool alone until you’ve checked it. Remote servers, browser sessions and tools that keep important state can stay directly connected.

| Windows setup | What happens |
| --- | --- |
| Automatic | Starts connected. Sleep requires a supported handshake, a complete tool list and an explicit restart declaration. |
| On demand | You’ve checked that a restart is safe. The gateway can sleep after a supported handshake and discovery, unless the server declares otherwise. |
| Keep connected | Preserves the session after startup until the client disconnects. A server declaration cannot override your choice. |

For new connections, use `--sleep-mode automatic`, `--sleep-mode reviewed` or `--sleep-mode connected` with the Windows apply command. As before, using apply with explicit confirmation and no mode means you reviewed the tool. To change a choice, close the client, restore the direct launch and connect it again. A change to a newly reviewed settings entry keeps it connected until you review it again. Existing launchers retain their behavior until you reconnect them.

### SSH tunnels and other long-lived connections

Choose **Keep connected** when a tool owns an SSH tunnel or a database session you need to keep. Other idle tools can still sleep. When the client closes, SleepyRAM shuts down the tool and its helpers.

Before sleeping a tool, SleepyRAM checks whether it or a helper has an open, opening or listening TCP socket. If it finds one, it waits and checks again. The Windows dashboard shows **TCP active**. A connection pool or a background listener can keep a tool awake too.

This check can miss a connection that opens after the check, a separate process, or traffic outside TCP. If Windows cannot report TCP activity, SleepyRAM keeps the tool awake and checks again. The Python gateway needs `psutil` for this check. Without it, use Keep connected or have the server request protection before opening a resource.

If a tunnel stops responding after your PC wakes, check for unfinished work first. Close and reopen the affected tunnel in the tool that created it. This starts a fresh SSH session and ends any connections still using the old tunnel. SleepyRAM leaves other sessions alone.

If a server crashes, the gateway ends the session. An unfinished request might have already changed something. Check the result before you retry. SleepyRAM does not replay the request or move the old session’s page tokens to another process. If the network drops, the tool or its user needs to reconnect the tunnel.

### For server authors

Only declare restart safety if stopping between calls cannot lose user work. The Windows gateway recognizes this optional initialization capability.

```json
{"capabilities":{"tools":{},"experimental":{"ai.zerofoundry.sleepyram/stateless":true}}}
```

Automatic mode treats a missing declaration as unknown. A false value, a string instead of a boolean or another experimental capability prevents automatic sleep.

## Keep an SSH tunnel open

If a tool opens an SSH tunnel, choose **Keep connected** or leave that tool running directly. Other tools can still sleep. If the process that owns the tunnel stops, the connection closes. Starting that process again creates a new session.

Use **On demand** for a tunnel owner only if it requests protection before opening each tunnel and keeps that protection until cleanup finishes. Test with a client outside the tool. Keep the same connection open across idle time and a manual nap. Check that closing one tunnel leaves the others working. After the last tunnel closes, the tool should be able to sleep and wake again.

## Keeping a live server awake between calls

The Windows and Python stdio gateways protect live pages automatically. When a list response contains a nonempty string `nextCursor`, the gateway keeps that process alive through idle timeouts and nap requests. A successful continuation consumes the cursor and protects the next one, if present. An error leaves the original deadline in place for retries. This covers tools, resources, resource templates and prompts. Cached discovery that already combined all pages needs no hold.

**Each cursor gets 15 minutes by default.** To change it, add `--cursor-ttl 300` before the gateway command's `--` separator for a five-minute limit. Supply 1 to 86400 seconds. The ordinary `--idle` setting is independent. A new page starts a fresh deadline for its next cursor. Unrelated calls do not extend it.

After the deadline the cursor stops blocking sleep. If normal idle time has already elapsed and nothing else is active, the process can sleep on the next check. Otherwise the normal idle rules still apply. A late request for a remembered expired cursor gets error `-32602`. Repeat the list request without the cursor to start over. The gateway remembers up to 256 expired entries in memory per connection and accepts a reissued cursor.

The gateway tracks distinct (method, cursor) pairs, so clients sharing the same cursor share one hold. A server can still expire its own cursors. No hold protects against a crash or client disconnect.

### Why is the server awake?

Activity distinguishes startup, an active request, a subscription, an unfinished page, a protected session, and a connection you chose to keep. With multiple pages, the countdown shows the next bookmark to expire. A second bookmark can still prevent sleep when the first one expires. Older gateways may only show “Connected.”

The heartbeat reports a fixed reason code and, for a bookmark, the remaining seconds. A reason never includes a cursor, resource address or handle key. “Session protected” describes a hold, not a claim that a particular resource such as an SSH tunnel is open.

### Experimental protection for server authors

When a server can open a resource independently of a tool call, use the acknowledged extension below. Enable it only with gateways known to support it. Older gateways can forward unrecognized requests to the agent. For a server without this agreement, keep the connection direct or stateful.

1. Wait until initialization is complete. Choose a distinct opaque key per open resource. Never use credentials, URLs, file names or connection strings. Send this private server-to-gateway request before opening anything.

```json
{"jsonrpc":"2.0","id":17,"method":"zerofoundry.ai/sleepyram/hold","params":{"key":"window-1","active":true}}
```

2. Wait for the matching successful response on the same connection. The gateway records protection before replying. If a nap wins first, the server receives no acknowledgement. On timeout, error or disconnect, do not open the resource.

```json
{"jsonrpc":"2.0","id":17,"result":{"active":true}}
```

3. Keep the protection through the entire lifetime of the resource. A failed or cancelled open still needs cleanup. After cleanup completes, release the same key using a fresh request ID and wait for the matching false result. Do not reuse a key while a release is outstanding.

```json
{"jsonrpc":"2.0","id":18,"method":"zerofoundry.ai/sleepyram/hold","params":{"key":"window-1","active":false}}
```

Reapplying an existing key is idempotent. Releasing one key preserves every other hold. After the last protection clears, normal sleep rules resume. A malformed protection message or tracking overflow keeps this process connected until disconnect. The limit is 256 keys and cursors combined, with up to 4096 UTF-8 bytes per key. A new process starts with fresh holds.

The legacy notification `notifications/zerofoundry.ai/sleepyram/hold` still works during an active call. It has no acknowledgement. Use the request above for races between opening a resource and sleeping. Neither protocol protects against a crash, a forced shutdown or client disconnect.

Run `python -m pytest tests/test_sleepy_gateway.py -k "cursor or handle_survives or guard or barrier or safety_startup"` with the test dependencies installed. Repeat with `SLEEPY_TEST_BINARY` set to the absolute path of a freshly built Windows executable. The timed per-process user hold test is specific to Windows.
