"""SleepyRAM gateway: start a local MCP server on first use, stop it when idle.

An AI agent's config runs this file in place of the real stdio server:

  python -E -B sleepy_gateway.py --sleepy-ram --client CLIENT --name NAME [--idle S] -- <real command> <args...>

The agent talks to this small process. When the agent opens with a legacy
initialize whose protocol version this server has already answered (a learned
handshake), initialize, tools/list, resources/list and prompts/list are answered
from the saved catalog, and the real server starts only on tools/call,
resources/read, prompts/get or completion/complete, stopping after --idle
seconds with no call. Any other first frame (a newer protocol such as
server/discover with per-request metadata, a version not yet seen, or no catalog
at all) gets a transparent pipe to the real server for the whole session; the
pipe also learns the handshake and lists so the next session can be cached. Requests from the server to the agent (sampling,
elicitation, roots, ping) and its notifications go through to the agent, so the
real server behaves as if connected directly.

PCGuvnah coordinates through files in the per-user state directory:
  gateways/<pid>.json  this gateway's heartbeat (written every 5 s, removed on exit)
  nap.json             a request to stop idle servers now
  policy.json          the CPU priority for servers as they start

This file is standalone (standard library, plus psutil if installed): agents
launch the per-user copy with python -E -B, so the package is not on sys.path.
-E ignores PYTHON* variables; installed packages (psutil) stay importable. Never
print to stdout except protocol messages. Logs go to stderr.
"""
import argparse
import asyncio
import json
import math
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import threading
import time

_psutil = False  # imported on first use, so the agent's first answer is not delayed


def ps():
    """psutil if installed (process-tree memory, priority and kill), else None."""
    global _psutil
    if _psutil is False:
        try:
            import psutil as mod
        except Exception:  # pragma: no cover - exercised only without psutil
            mod = None
        _psutil = mod
    return _psutil

VERSION = '1.0.0'
PROTO = '2025-11-25'
KNOWN_PROTOS = ('2024-11-05', '2025-03-26', '2025-06-18', '2025-11-25')
LIMIT = 256 * 1024 * 1024
LISTS = ('resources/list', 'resources/templates/list', 'prompts/list')
CALLS = ('tools/call', 'resources/read', 'prompts/get', 'completion/complete',
         'resources/subscribe', 'resources/unsubscribe')
PRIORITIES = ('normal', 'below_normal', 'idle')
HOLD_REQUEST = 'zerofoundry.ai/sleepyram/hold'
HOLD_NOTIFY = 'notifications/' + HOLD_REQUEST
HEARTBEAT = 5.0
POLL = 1.0
STALE = 20.0
SESSION_LOST = {'code': -32603, 'message': 'Server connection lost. The outcome is unknown. '
                'The request was not retried. Check the result before reconnecting.'}


# ---------------------------------------------------------------- state files

def state_dir():
    """Per-user directory. SLEEPY_RAM_HOME overrides it (tests, portable installs)."""
    override = os.environ.get('SLEEPY_RAM_HOME')
    if override:
        base = Path(override).resolve()
        if os.name == 'nt':  # outside the profile, a folder may be shared with other users
            home = Path.home().resolve()
            temp = Path(os.environ.get('TEMP') or home).resolve()
            if not (base.is_relative_to(home) or base.is_relative_to(temp)):
                raise UnsafeState('SLEEPY_RAM_HOME must be inside your user profile (%s)' % home)
    elif os.name == 'nt':
        root = Path(os.environ.get('LOCALAPPDATA') or Path.home() / 'AppData' / 'Local')
        base, legacy = root / 'SleepyRAM', root / 'PCGuvnah' / 'sleepy'
        base = legacy if legacy.is_dir() and not base.exists() else base  # installs from before the rename
    else:
        root = Path(os.environ.get('XDG_STATE_HOME') or Path.home() / '.local' / 'state')
        base, legacy = root / 'sleepyram', root / 'pcguvnah' / 'sleepy'
        base = legacy if legacy.is_dir() and not base.exists() else base
    return base


class UnsafeState(Exception):
    pass


def private_dir(path):
    """Create a per-user folder. It holds the gateway code and config backups, so a
    folder reached through a link, or (POSIX) owned by someone else, is refused."""
    path = Path(path)
    path.mkdir(parents=True, exist_ok=True)
    junction = getattr(path, 'is_junction', lambda: False)
    if path.is_symlink() or junction():
        raise UnsafeState('%s is a link; SleepyRAM keeps its state only in a real folder' % path)
    if os.name != 'nt':
        st = path.stat()
        if st.st_uid != os.getuid():
            raise UnsafeState('%s belongs to another user' % path)
        try:
            os.chmod(path, 0o700)
        except OSError:
            pass
    return path


def atomic_write_json(path, obj):
    path = Path(path)
    private_dir(path.parent)
    tmp = path.with_name('.%s.%d.tmp' % (path.name, os.getpid()))
    data = json.dumps(obj, ensure_ascii=True, indent=1)
    with open(tmp, 'w', encoding='utf-8') as fh:
        fh.write(data)
    if os.name != 'nt':
        os.chmod(tmp, 0o600)
    os.replace(tmp, path)


def read_json(path):
    try:
        with open(path, encoding='utf-8') as fh:
            value = json.load(fh)
        return value if isinstance(value, dict) else None
    except (OSError, ValueError):
        return None


def catalog_key(client, name, scope=''):
    """A readable prefix plus a hash of the full identity, so no two servers share a file."""
    import hashlib
    ident = json.dumps([client, name, scope], ensure_ascii=False).encode('utf-8')
    raw = '%s--%s' % (client, name)
    return re.sub(r'[^A-Za-z0-9._-]+', '_', raw)[:80] + '-' + hashlib.sha256(ident).hexdigest()[:16]


def catalog_path(client, name, scope=''):
    return state_dir() / 'catalogs' / (catalog_key(client, name, scope) + '.json')


def log(*parts):
    print('[sleepy-ram]', *parts, file=sys.stderr, flush=True)


def encode(obj):
    return (json.dumps(obj, ensure_ascii=True, separators=(',', ':')) + '\n').encode('ascii')


def emit(obj):
    sys.stdout.buffer.write(encode({'jsonrpc': '2.0', **obj}))
    sys.stdout.buffer.flush()


class RPCError(Exception):
    def __init__(self, error):
        self.error = error
        super().__init__(error.get('message', 'RPC error'))


# ---------------------------------------------------------------- processes

def resolve(command):
    """Find the executable the way a shell would (PATHEXT on Windows: npx -> npx.cmd)."""
    if os.path.isabs(command) or os.sep in command or (os.altsep and os.altsep in command):
        return command
    return shutil.which(command) or command


def tree(pid):
    psutil = ps()
    if psutil is None or pid is None:
        return []
    try:
        root = psutil.Process(pid)
        return [root, *root.children(recursive=True)]
    except psutil.Error:
        return []


def tree_rss(pid):
    total = 0
    for proc in tree(pid):
        try:
            total += proc.memory_info().rss
        except Exception:
            pass
    return total


def tree_has_tcp(pid):
    """Return None for an incomplete OS snapshot. Never log socket details."""
    psutil = ps()
    if psutil is None:
        return False  # Standalone installs without psutil rely on explicit holds.
    active = (psutil.CONN_LISTEN, psutil.CONN_ESTABLISHED, psutil.CONN_SYN_SENT, psutil.CONN_SYN_RECV)
    try:
        procs = tree(pid)
    except (OSError, RuntimeError):
        return None
    complete = bool(procs)
    for proc in procs:
        try:
            # psutil < 6 used Process.connections().
            inspect = getattr(proc, 'net_connections', None) or proc.connections
            if any(item.status in active for item in inspect(kind='tcp')):
                return True
        except psutil.NoSuchProcess:
            continue  # This helper exited during the scan.
        except (psutil.Error, OSError, RuntimeError):
            # Windows can fail GetExtendedTcpTable with RuntimeError. Keep
            # looking for positive evidence in the remaining helpers.
            complete = False
    return False if complete else None


def set_tree_priority(pid, level):
    psutil = ps()
    if psutil is None or level not in PRIORITIES:
        return False
    if os.name == 'nt':
        value = {'normal': psutil.NORMAL_PRIORITY_CLASS,
                 'below_normal': psutil.BELOW_NORMAL_PRIORITY_CLASS,
                 'idle': psutil.IDLE_PRIORITY_CLASS}[level]
    else:
        value = {'normal': 0, 'below_normal': 10, 'idle': 19}[level]
    done = False
    for proc in tree(pid):
        try:
            if os.name != 'nt' and value < proc.nice():
                continue  # raising priority needs privileges; never fail on it
            proc.nice(value)
            done = True
        except Exception:
            pass
    return done


def kill_tree(pid):
    """npx/uvx/cmd launchers start grandchildren; end the whole tree."""
    procs = tree(pid)
    if procs:
        for proc in reversed(procs):
            try:
                proc.terminate()
            except Exception:
                pass
        _, alive = ps().wait_procs(procs, timeout=3)
        for proc in alive:
            try:
                proc.kill()
            except Exception:
                pass
        return
    if os.name == 'nt':
        import ctypes
        buf = ctypes.create_unicode_buffer(32768)
        n = ctypes.windll.kernel32.GetSystemDirectoryW(buf, len(buf))
        if not 0 < n < len(buf):
            raise ctypes.WinError()
        taskkill = os.path.join(buf.value, 'taskkill.exe')
        subprocess.run([taskkill, '/PID', str(pid), '/T', '/F'], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    else:
        try:
            os.kill(pid, 15)
        except OSError:
            pass


# ---------------------------------------------------------------- the real server

def own_windows_tree(proc):
    """Keep control of tunnel helpers even after their parent has exited."""
    if os.name != 'nt':
        return None
    import ctypes as c
    import weakref
    from ctypes.wintypes import DWORD, HANDLE

    class BasicLimits(c.Structure):
        _fields_ = [('per_process_time', c.c_int64), ('per_job_time', c.c_int64),
                    ('flags', DWORD), ('minimum_ws', c.c_size_t), ('maximum_ws', c.c_size_t),
                    ('active_processes', DWORD), ('affinity', c.c_size_t),
                    ('priority', DWORD), ('scheduling', DWORD)]

    class ExtendedLimits(c.Structure):
        _fields_ = [('basic', BasicLimits), ('io_counters', c.c_uint64 * 6),
                    ('memory_limits_and_peaks', c.c_size_t * 4)]

    kernel = c.WinDLL('kernel32', use_last_error=True)
    kernel.CreateJobObjectW.restype = HANDLE
    kernel.CreateJobObjectW.argtypes = [c.c_void_p, c.c_wchar_p]
    kernel.SetInformationJobObject.argtypes = [HANDLE, c.c_int, c.c_void_p, DWORD]
    kernel.AssignProcessToJobObject.argtypes = [HANDLE, HANDLE]
    kernel.CloseHandle.argtypes = [HANDLE]
    job = kernel.CreateJobObjectW(None, None)
    try:
        # Use the original process handle. Reopening a PID can target a
        # different process if the worker died during initialization.
        popen = proc._transport.get_extra_info('subprocess')
        limits = ExtendedLimits()
        limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if (job and kernel.SetInformationJobObject(job, 9, c.byref(limits), c.sizeof(limits))
                and kernel.AssignProcessToJobObject(job, int(popen._handle))):
            return weakref.finalize(proc, kernel.CloseHandle, job)
    except (AttributeError, TypeError, ValueError):
        pass  # Alternative event loops may not expose a Popen handle.
    if job:
        kernel.CloseHandle(job)
    log('Windows could not group this tool. Helpers may outlive a crash.')
    return None


class Child:
    """The real MCP server, started on demand and stopped when idle."""

    def __init__(self, client, name, argv, idle, startup, scope=''):
        self.client, self.name, self.argv, self.scope = client, name, argv, scope
        self.idle, self.startup = idle, startup
        self.proc = None
        self.close_job = None
        self.reader = None
        self.lost = asyncio.Event()  # terminal for this agent, unlike deliberate sleep
        self.pending = {}
        self.progress = {}
        self.counter = 0
        self.lock = asyncio.Lock()
        self.active = 0
        self.timer = None
        self.stamp = None
        self.checking_tcp = False
        self.tcp_held = False
        self.hello = None
        self.tools = None
        self.last_call = None
        self.client_init = {}      # the agent's initialize params, passed on
        self.on_request = None     # server -> agent request forwarder
        self.on_notify = None      # server -> agent notification forwarder
        self.priority = 'normal'
        self.generation = 0        # bumps on every start; stale replies are dropped
        self.stateful = False      # keep session state until the client disconnects
        self.stay_awake = False    # direct mode: connected for the agent's whole session
        self.awaiting_init = False
        self.holds = {}
        self.prompts = set()
        self.cursor_ttl = 900
        self.expired_cursors = {}
        self.hold_overflow = False
        self.subscriptions = set() # live resources/subscribe URIs keep the server up
        self.expected_proto = None # the version promised to the agent from the catalog
        self.on_drift = None       # called when the live server answers differently

    def alive(self):
        return self.proc is not None and self.proc.returncode is None

    @property
    def pid(self):
        return self.proc.pid if self.alive() else None

    def connection_lost(self, proc):
        # An old reader may finish after deliberate sleep or after a new wake.
        if proc is not self.proc or self.lost.is_set():
            return
        self.lost.set()
        log('Server connection lost. Reconnect to start a new session.')
        for future in self.pending.values():
            if not future.done():
                future.set_exception(RPCError(SESSION_LOST))

    async def send(self, msg):
        proc = self.proc
        if self.lost.is_set() or proc is None:
            raise RPCError(SESSION_LOST)
        try:
            proc.stdin.write(encode({'jsonrpc': '2.0', **msg}))
            await proc.stdin.drain()
        except OSError:
            self.connection_lost(proc)
            raise RPCError(SESSION_LOST) from None

    def next_id(self):
        self.counter += 1
        return 'sr%d' % self.counter

    async def request(self, method, params, progress_token=None, rid=None):
        rid = rid or self.next_id()
        fut = asyncio.get_running_loop().create_future()
        self.pending[rid] = fut
        if progress_token is not None:
            self.progress[rid] = progress_token
        try:
            await self.send({'id': rid, 'method': method, 'params': params})
            return await fut
        finally:
            if fut.done() and not fut.cancelled():
                fut.exception()  # a broken write can also fail the pending read
            self.pending.pop(rid, None)
            self.progress.pop(rid, None)

    async def answer_locally(self, msg):
        method = msg['method']
        if method == 'ping':
            reply = {'result': {}}
        elif method == 'roots/list':
            reply = {'result': {'roots': []}}
        else:
            reply = {'error': {'code': -32601, 'message': 'No agent connected (catalog refresh)'}}
        await self.send({'id': msg['id'], **reply})

    async def read_loop(self, proc):
        try:
            while True:
                line = await proc.stdout.readline()
                if not line or proc is not self.proc:
                    break
                try:
                    msg = json.loads(line)
                except ValueError:
                    log(self.name, 'ignored a non-JSON line from the server')
                    continue
                if not isinstance(msg, dict):
                    continue
                if 'method' in msg:
                    if msg['method'] in (HOLD_REQUEST, HOLD_NOTIFY):
                        await self.handle_hold(msg, proc)
                        continue
                    if 'id' in msg:  # server -> agent request
                        if self.on_request and msg['method'] != 'ping':
                            await self.on_request(self, msg)
                        else:
                            await self.answer_locally(msg)
                    elif self.on_notify:
                        self.on_notify(self, msg)
                    continue
                fut = self.pending.get(msg.get('id'))
                if fut and not fut.done():
                    if 'error' in msg:
                        fut.set_exception(RPCError(msg['error']))
                    else:
                        fut.set_result(msg.get('result', {}))
        finally:
            self.connection_lost(proc)

    async def start(self):
        flags = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
        self.generation += 1
        argv = [resolve(self.argv[0]), *self.argv[1:]]
        self.proc = await asyncio.create_subprocess_exec(
            *argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=sys.stderr if self.on_request else subprocess.DEVNULL,
            creationflags=flags, limit=LIMIT)
        self.close_job = own_windows_tree(self.proc)
        if self.priority != 'normal':
            set_tree_priority(self.proc.pid, self.priority)
        self.reader = asyncio.create_task(self.read_loop(self.proc))
        init = {'protocolVersion': self.client_init.get('protocolVersion') or PROTO,
                'capabilities': self.client_init.get('capabilities') or {},
                'clientInfo': self.client_init.get('clientInfo') or {'name': 'sleepy-ram', 'version': VERSION}}
        self.hello = await asyncio.wait_for(self.request('initialize', init), self.startup)
        live = self.hello.get('protocolVersion')
        if self.expected_proto and live != self.expected_proto:
            if self.on_drift:
                self.on_drift(self.expected_proto)
            raise RPCError({'code': -32603, 'message': '%s now answers with protocol %s, not the %s it gave before; '
                            'restart the AI agent to reconnect' % (self.name, live, self.expected_proto)})
        await self.send({'method': 'notifications/initialized'})
        self.tools = await self.list_tools()
        log(self.name, 'started with', len(self.tools), 'tools')

    async def list_tools(self):
        tools, params = [], {}
        if (self.hello or {}).get('capabilities', {}).get('tools') is None:
            return tools
        while True:
            page = await self.request('tools/list', params)
            tools.extend(page.get('tools', []))
            if not page.get('nextCursor'):
                return tools
            params = {'cursor': page['nextCursor']}

    async def stop(self):
        if self.timer:
            self.timer.cancel()
            self.timer = None
        self.tcp_held = False
        proc, self.proc = self.proc, None
        close_job, self.close_job = self.close_job, None
        reader, self.reader = self.reader, None
        if reader:
            reader.cancel()
        if proc is None:
            return
        if close_job:
            close_job()
        if proc.returncode is None:
            if not close_job:
                await asyncio.to_thread(kill_tree, proc.pid)
            try:
                await asyncio.wait_for(proc.wait(), 5)
            except asyncio.TimeoutError:
                pass
        if proc.returncode is not None:
            # Descendants may still own the write end. asyncio.Process has no
            # public close() for its read pipe. Close only an exited transport.
            transport = getattr(proc, '_transport', None)
            if transport is not None:
                transport.close()
        if reader:
            await asyncio.gather(reader, return_exceptions=True)
        log(self.name, 'stopped')

    def arm_timer(self, delay=None):
        if self.timer:
            self.timer.cancel()
        stamp = time.monotonic()
        self.stamp = stamp
        self.timer = asyncio.get_running_loop().call_later(
            self.idle if delay is None else delay, lambda: asyncio.create_task(self.nap(0, stamp)))

    def keep_up(self):
        return (self.stay_awake or self.stateful or self.hold_overflow
                or bool(self.subscriptions or self.holds or self.prompts or self.pending))

    def awake_reason(self):
        # Called on the event loop so the snapshot never races a hold change.
        if not self.alive():
            return 'asleep', None
        if self.lock.locked():
            return 'starting', None
        if self.active or self.prompts or self.pending:
            return 'request', None
        if self.stateful:
            return 'kept', None
        if self.stay_awake:
            return 'connected', None
        if self.subscriptions:
            return 'subscription', None
        if self.hold_overflow or None in self.holds.values():
            return 'protected', None
        if self.holds:
            return 'page', max(0, math.ceil(min(self.holds.values()) - time.monotonic()))
        if self.tcp_held is None:
            return 'checking', None
        if self.tcp_held:
            return 'connection', None
        return 'idle', None

    def idle_after_cleanup(self):
        self.last_call = time.time()
        if not self.active and self.alive() and not self.keep_up():
            self.arm_timer()

    async def handle_hold(self, msg, proc):
        # No await between checking the generation, pinning and writing the ACK.
        # stop() detaches proc before its first await. A stale child gets no ACK.
        if proc is not self.proc or not self.alive():
            return
        params = msg.get('params')
        request = msg['method'] == HOLD_REQUEST and type(msg.get('id')) in (int, str)
        if request and (self.on_request is None or self.lock.locked() or self.awaiting_init):
            # Initial discovery can be interrupted and can never promise a session.
            await self.send({'id': msg['id'], 'error': {'code': -32603,
                             'message': 'Wait for startup to finish before opening a resource.'}})
            return
        valid = request or (msg['method'] == HOLD_NOTIFY and 'id' not in msg)
        if (not valid or not isinstance(params, dict) or not isinstance(params.get('active'), bool)
                or not isinstance(params.get('key'), str) or not params['key']):
            self.hold_overflow = True  # ambiguous state, keep this process connected
        else:
            self.set_hold('handle', params['key'], params['active'])
        self.idle_after_cleanup()
        if 'id' in msg:
            if self.hold_overflow:
                reply = {'error': {'code': -32602, 'message': 'Protection unavailable. Do not open the resource.'}}
            else:
                reply = {'result': {'active': params['active']}}
            await self.send({'id': msg['id'], **reply})

    def set_hold(self, scope, key, active):
        if not isinstance(key, str) or not key or self.hold_overflow:
            return
        pair = (scope, key)
        if not active:
            self.holds.pop(pair, None)
        elif len(key.encode('utf8', 'surrogatepass')) > 4096 or (len(self.holds) >= 256 and pair not in self.holds):
            self.hold_overflow = True  # stay connected instead of dropping a live hold
        else:
            self.expired_cursors.pop(pair, None)
            self.holds[pair] = None if scope == 'handle' else time.monotonic() + self.cursor_ttl

    def expire_cursors(self):
        now = time.monotonic()
        for pair, deadline in list(self.holds.items()):
            if deadline is not None and deadline <= now:
                del self.holds[pair]
                if len(self.expired_cursors) >= 256:
                    del self.expired_cursors[next(iter(self.expired_cursors))]
                self.expired_cursors[pair] = None

    async def nap(self, min_idle, stamp=None):
        """Check for TCP tunnels only when a timer or the controller would stop us."""
        def eligible():
            return (self.alive() and not self.lost.is_set() and not self.active and not self.keep_up()
                    and self.idle_seconds() >= min_idle and (stamp is None or stamp == self.stamp))

        async with self.lock:
            if self.checking_tcp or not eligible():
                return False
            self.checking_tcp = True
            proc, last = self.proc, self.last_call
        try:
            # Let requests and new protection acknowledgements proceed during the
            # OS query. Any activity invalidates the snapshot before we can sleep.
            connected = await asyncio.to_thread(tree_has_tcp, proc.pid)
            async with self.lock:
                if self.proc is not proc or self.last_call != last or not eligible():
                    return False
                self.tcp_held = connected
                if connected is not False:
                    self.arm_timer(delay=5)
                    return False
                await self.stop()
                return True
        finally:
            self.checking_tcp = False

    def idle_seconds(self):
        return 0.0 if self.last_call is None else max(0.0, time.time() - self.last_call)

    async def ensure(self):
        async with self.lock:
            if self.timer:
                self.timer.cancel()
                self.timer = None
            if self.proc is not None and not self.alive():
                self.connection_lost(self.proc)
            if self.lost.is_set():
                raise RPCError(SESSION_LOST)
            if self.proc is None:
                self.holds.clear()
                self.prompts.clear()
                self.hold_overflow = False
                self.subscriptions.clear()  # a new process has none
                try:
                    await self.start()
                except OSError:
                    self.connection_lost(self.proc)
                    await self.stop()
                    raise RPCError(SESSION_LOST) from None
                except BaseException:
                    await self.stop()  # never leave a half-started server behind
                    raise
            self.tcp_held = False
            self.active += 1
            self.last_call = time.time()

    def release(self):
        self.active -= 1
        self.last_call = time.time()
        if self.active == 0 and self.alive() and (not self.keep_up() or self.holds):
            self.arm_timer()

    async def call(self, method, params, on_sent=None):
        await self.ensure()
        try:
            token = (params.get('_meta') or {}).get('progressToken')
            rid = self.next_id()
            if on_sent:
                on_sent(rid)
            # Never retried: a submitted tool call may already have changed state.
            result = await self.request(method, params, token, rid)
            if method in ('tools/list',) + LISTS and isinstance(result, dict):
                field = 'resourceTemplates' if method == 'resources/templates/list' else method.split('/')[0]
                if isinstance(result.get(field), list):
                    self.set_hold(method, params.get('cursor'), False)
                    self.set_hold(method, result.get('nextCursor'), True)
            return result
        finally:
            # A malformed agent request must not kill other calls or live holds.
            self.release()


# ---------------------------------------------------------------- catalog

CACHED_CAPS = ('tools', 'resources', 'prompts', 'completions', 'logging')


def handshake_of(hello):
    """What a server answered to initialize, keeping only the parts a cache can stand in for."""
    caps = (hello or {}).get('capabilities') or {}
    return {'protocolVersion': hello.get('protocolVersion'),
            'serverInfo': hello.get('serverInfo') or {},
            'instructions': hello.get('instructions') or '',
            'capabilities': {k: caps[k] for k in CACHED_CAPS if k in caps},
            'cacheable': set(caps) <= set(CACHED_CAPS) | {'experimental'} and not caps.get('experimental')}


def load_catalog(client, name, scope=''):
    return read_json(catalog_path(client, name, scope))


def save_catalog(client, name, catalog, scope=''):
    atomic_write_json(catalog_path(client, name, scope), catalog)


async def build_catalog(child):
    """Start the real server once and record what it advertises (no env, no secrets)."""
    await child.ensure()
    try:
        caps = child.hello.get('capabilities', {})
        requested = child.client_init.get('protocolVersion') or PROTO
        catalog = {
            'built': time.strftime('%Y-%m-%dT%H:%M:%S'),
            'gateway': VERSION,
            'handshakes': {requested: handshake_of(child.hello)},
            'tools': child.tools,
        }
        for method in LISTS:
            kind = method.split('/')[0]
            key = 'resourceTemplates' if 'templates' in method else kind
            if kind in caps:
                items, params = [], {}
                try:
                    for _ in range(1000):  # follow every page
                        page = await asyncio.wait_for(child.request(method, params), child.startup)
                        items.extend(page.get(key) or [])
                        if not page.get('nextCursor'):
                            break
                        params = {'cursor': page['nextCursor']}
                except Exception:
                    pass
                catalog[method] = {key: items}
        if child.lost.is_set():
            raise RPCError(SESSION_LOST)
        save_catalog(child.client, child.name, catalog, child.scope)
        return catalog
    finally:
        child.release()


# ---------------------------------------------------------------- the gateway

class Gateway:
    def __init__(self, child, catalog):
        self.child, self.catalog = child, catalog
        self.up_counter = 0
        self.up_pending = {}      # our id sent to the agent -> (child, child's request id)
        self.down_ids = {}        # agent request id -> child request id (for cancellation)
        self.tasks = {}
        self.last_nap = None
        self.last_policy = None
        child.on_request = self.forward_request
        child.on_drift = self.forget_handshake
        child.on_notify = self.forward_notification

    # server -> agent
    async def forward_request(self, child, msg):
        self.up_counter += 1
        up_id = 'gw%d' % self.up_counter
        for key in [k for k, v in self.up_pending.items() if v[0] != child.generation]:
            del self.up_pending[key]  # requests from a server process that has since stopped
        self.up_pending[up_id] = (child.generation, msg['id'])
        child.prompts.add(up_id)
        emit({'id': up_id, 'method': msg['method'], 'params': msg.get('params') or {}})

    def forget_handshake(self, proto):
        self.catalog.get('handshakes', {}).pop(proto, None)
        save_catalog(self.child.client, self.child.name, self.catalog, self.child.scope)

    def forward_notification(self, child, msg):
        method = msg.get('method', '')
        if method == 'notifications/cancelled':
            params = msg.get('params')
            if not isinstance(params, dict):
                return
            rid = params.get('requestId')
            for key, entry in list(self.up_pending.items()):
                if entry == (child.generation, rid):
                    self.up_pending.pop(key, None)
                    child.prompts.discard(key)
                    child.idle_after_cleanup()
            return
        if method == 'notifications/progress':
            token = (msg.get('params') or {}).get('progressToken')
            if token in child.progress.values():
                emit(msg)
        elif method == 'notifications/tools/list_changed':
            asyncio.create_task(self.reload_tools())
        elif method in ('notifications/message', 'notifications/resources/updated',
                        'notifications/resources/list_changed', 'notifications/prompts/list_changed'):
            emit(msg)

    async def reload_tools(self):
        try:
            tools = await self.child.list_tools()
        except Exception as exc:
            log(self.child.name, 'could not reload tools:', exc)
            return
        self.child.tools = tools
        if self.refresh_if_changed():
            emit({'method': 'notifications/tools/list_changed'})

    async def deliver_reply(self, msg):
        entry = self.up_pending.pop(msg.get('id'), None)
        if entry is None or not self.child.alive() or entry[0] != self.child.generation:
            return
        child_id = entry[1]
        reply = {'id': child_id}
        reply.update({'error': msg['error']} if 'error' in msg else {'result': msg.get('result', {})})
        try:
            await self.child.send(reply)
        except Exception:
            pass
        finally:
            if self.child.generation == entry[0]:
                self.child.prompts.discard(msg['id'])
                self.child.idle_after_cleanup()

    # agent -> server
    async def handle(self, msg):
        method, params = msg.get('method'), msg.get('params') or {}
        cat = self.catalog
        if method == 'initialize':
            self.child.client_init = {k: params.get(k) for k in ('protocolVersion', 'capabilities', 'clientInfo')}
            proto = params.get('protocolVersion')
            hs = cat['handshakes'][proto]  # serve() only routes here when this exists
            self.child.expected_proto = hs.get('protocolVersion')
            caps = json.loads(json.dumps(hs.get('capabilities', {})))
            caps['tools'] = dict(caps.get('tools') or {}, listChanged=True) if 'tools' in caps else caps.get('tools')
            if caps.get('tools') is None:
                caps.pop('tools', None)
            note = ('Started on demand: the first call to a ' + self.child.name +
                    ' tool can take some seconds while it starts.')
            return {'protocolVersion': hs.get('protocolVersion'),
                    'serverInfo': hs.get('serverInfo') or {'name': self.child.name, 'version': '0'},
                    'capabilities': caps,
                    'instructions': ((hs.get('instructions') or '') + '\n\n' + note).strip()}
        if method == 'ping':
            return {}
        if method in ('tools/list',) + LISTS:
            self.child.expire_cursors()
            cursor = params.get('cursor')
            if isinstance(cursor, str) and (method, cursor) in self.child.expired_cursors:
                raise RPCError({'code': -32602, 'message': 'Cursor expired. Restart from the first page without a cursor.'})
            stored = cat.get('tools') if method == 'tools/list' else cat.get(method)
            if stored is not None and not params.get('cursor'):
                return {'tools': stored} if method == 'tools/list' else stored
            result = await self.child.call(method, params)  # not cached yet: ask the server
            if not params.get('cursor') and not result.get('nextCursor'):
                if method == 'tools/list':
                    cat['tools'] = result.get('tools', [])
                else:
                    cat[method] = result
                save_catalog(self.child.client, self.child.name, cat, self.child.scope)
            return result
        if method in CALLS:
            up_id = msg.get('id')
            try:
                result = await self.child.call(method, params, on_sent=lambda cid: self.down_ids.__setitem__(up_id, cid))
            finally:
                self.down_ids.pop(up_id, None)
            if method == 'tools/call':
                self.refresh_if_changed()
            elif method == 'resources/subscribe' and params.get('uri'):
                self.child.subscriptions.add(params['uri'])
            elif method == 'resources/unsubscribe':
                self.child.subscriptions.discard(params.get('uri'))
                if not self.child.keep_up() and self.child.active == 0 and self.child.alive():
                    self.child.arm_timer()
            return result
        if method == 'logging/setLevel':
            if self.child.alive():
                return await self.child.call(method, params)
            return {}
        raise RPCError({'code': -32601, 'message': 'Method not found'})

    async def handle_notification(self, msg):
        method = msg.get('method')
        params = msg.get('params') or {}
        if method == 'notifications/cancelled':
            rid = params.get('requestId')
            child_id = self.down_ids.get(rid)
            if child_id and self.child.alive():
                try:
                    await self.child.send({'method': 'notifications/cancelled',
                                           'params': {'requestId': child_id, 'reason': params.get('reason', '')}})
                except Exception:
                    pass
            task = self.tasks.get(rid)
            if task:
                task.cancel()
        elif method == 'notifications/roots/list_changed' and self.child.alive():
            try:
                await self.child.send({'method': method})
            except Exception:
                pass

    def refresh_if_changed(self):
        tools = self.child.tools
        if tools is None:
            return False
        if json.dumps(tools, sort_keys=True) != json.dumps(self.catalog.get('tools', []), sort_keys=True):
            self.catalog['tools'] = tools
            self.catalog['built'] = time.strftime('%Y-%m-%dT%H:%M:%S')
            save_catalog(self.child.client, self.child.name, self.catalog, self.child.scope)
            log(self.child.name, 'catalog updated')
            return True
        return False

    # PCGuvnah coordination
    def heartbeat(self, snapshot):
        child = self.child
        reason, seconds = snapshot
        state = 'busy' if reason in ('request', 'starting') else ('asleep' if reason == 'asleep' else 'awake')
        record = {
            'client': child.client, 'server': child.name, 'scope': child.scope, 'gateway_pid': os.getpid(),
            'child_pid': child.pid, 'state': state, 'in_flight': child.active,
            'awake_reason': reason, 'next_page_seconds': seconds,
            'idle_seconds': round(child.idle_seconds(), 1) if child.alive() else None,
            'last_call_at': child.last_call, 'rss_bytes': tree_rss(child.pid) if child.alive() else 0,
            'priority': child.priority, 'updated_at': time.time(), 'version': VERSION,
            'mode': 'connected' if child.stay_awake or (child.alive() and child.keep_up()) else 'on-demand',
        }
        atomic_write_json(state_dir() / 'gateways' / ('%d.json' % os.getpid()), record)

    def read_controls(self):
        """Return (nap request or None, policy). Ignores malformed or old requests."""
        base = state_dir()
        now = time.time()
        nap = read_json(base / 'nap.json')
        if nap is not None:
            at = nap.get('requested_at')
            ok = isinstance(at, (int, float)) and at == at and at != self.last_nap \
                and now - 60 <= at <= now + 5  # not stale, not from the future
            if ok:
                self.last_nap = at
            else:
                nap = None
        policy = read_json(base / 'policy.json') or {}
        level = policy.get('priority')
        owner = policy.get('owner_pid')
        if owner is not None:
            psutil = ps()
            if not isinstance(owner, int) or (psutil is not None and not psutil.pid_exists(owner)):
                level = 'normal'  # the controller that set it has gone
        return nap, level if level in PRIORITIES else 'normal'

    async def control_loop(self):
        start_nap = read_json(state_dir() / 'nap.json') or {}
        self.last_nap = start_nap.get('requested_at')  # never act on a request older than this gateway
        prior_reason = None
        beat = time.monotonic() - HEARTBEAT + 1.5  # first heartbeat after the agent's first answer
        while True:
            try:
                # A descendant can inherit the server's stdout and delay EOF.
                if self.child.proc is not None and not self.child.alive():
                    self.child.connection_lost(self.child.proc)
                    return
                if self.child.holds:
                    self.child.expire_cursors()
                    if not self.child.keep_up():
                        await self.child.nap(self.child.idle)
                nap, level = self.read_controls()
                if level != self.child.priority:
                    self.child.priority = level
                    if self.child.alive():
                        await asyncio.to_thread(set_tree_priority, self.child.pid, level)
                if nap:
                    min_idle = nap.get('min_idle_seconds', 60)
                    if isinstance(min_idle, bool) or not isinstance(min_idle, (int, float)) or min_idle != min_idle:
                        min_idle = 60
                    min_idle = max(0, min(int(min(min_idle, 86400)), 86400))
                    await self.child.nap(min_idle)
                snapshot = self.child.awake_reason()
                if time.monotonic() - beat >= HEARTBEAT or snapshot[0] != prior_reason:
                    beat = time.monotonic()
                    await asyncio.to_thread(self.heartbeat, snapshot)
                    prior_reason = snapshot[0]
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                log('control loop:', exc)
            await asyncio.sleep(POLL)


def cached_session_possible(catalog, first):
    """Serve from the catalog only for a legacy initialize this server has answered before."""
    if not catalog or not isinstance(first, dict) or first.get('method') != 'initialize' or 'id' not in first:
        return False
    proto = (first.get('params') or {}).get('protocolVersion')
    hs = (catalog.get('handshakes') or {}).get(proto)
    return proto in KNOWN_PROTOS and isinstance(hs, dict) and hs.get('cacheable') is True


class AgentInput:
    """One read at a time. A lost child must not wait for the agent to close stdin."""

    def __init__(self, child):
        self.loop = asyncio.get_running_loop()
        self.lost = asyncio.create_task(child.lost.wait())
        self.requests = queue.SimpleQueue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        # Use an independent buffer. A blocked daemon must never own the
        # interpreter's stdin lock during shutdown, including on Windows.
        with os.fdopen(os.dup(sys.stdin.fileno()), 'rb') as stream:
            while True:
                future = self.requests.get()
                try:
                    line = stream.readline()
                except OSError:
                    line = b''
                try:
                    self.loop.call_soon_threadsafe(self._deliver, future, line)
                except RuntimeError:  # gateway exited while the agent was reading
                    return
                if not line:
                    return

    @staticmethod
    def _deliver(future, line):
        if not future.done():
            future.set_result(line)

    async def readline(self):
        future = self.loop.create_future()
        self.requests.put(future)
        await asyncio.wait((future, self.lost), return_when=asyncio.FIRST_COMPLETED)
        return b'' if self.lost.done() else future.result()


async def pipe_session(child, first_line, catalog, agent):
    """Connect the agent straight to the real server, unchanged, and learn its catalog."""
    flags = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
    child.generation += 1
    child.stay_awake = True
    outstanding = {}
    try:
        child.proc = await asyncio.create_subprocess_exec(
            resolve(child.argv[0]), *child.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=sys.stderr, creationflags=flags, limit=LIMIT)
        child.close_job = own_windows_tree(child.proc)
    except OSError:
        child.connection_lost(None)
        try:
            first = json.loads(first_line)
        except ValueError:
            return 1
        if isinstance(first, dict) and 'id' in first:
            emit({'id': first['id'], 'error': SESSION_LOST})
        return 1
    if child.priority != 'normal':
        set_tree_priority(child.proc.pid, child.priority)
    child.last_call = time.time()
    learn = {'asked': {}, 'requested': None, 'hello': None, 'saved': False}
    catalog = catalog or {'handshakes': {}}

    def learn_now():
        """Save the handshake as soon as it is known, so the agent's next window can sleep."""
        proto, hello = learn['requested'], learn['hello']
        if proto in KNOWN_PROTOS and hello and 'tools' in catalog:
            catalog.setdefault('handshakes', {})[proto] = handshake_of(hello)
            catalog['built'] = time.strftime('%Y-%m-%dT%H:%M:%S')
            catalog['gateway'] = VERSION
            try:
                save_catalog(child.client, child.name, catalog, child.scope)
            except OSError:
                return
            learn['saved'] = True

    def watch_up(line):
        try:
            msg = json.loads(line)
        except ValueError:
            return
        if not isinstance(msg, dict) or 'method' not in msg:
            return
        params = msg.get('params') if isinstance(msg.get('params'), dict) else {}
        if msg['method'] == 'notifications/cancelled':
            cancelled = json.dumps(params.get('requestId'))
            outstanding.pop(cancelled, None)
            learn['asked'].pop(cancelled, None)
        if 'id' not in msg:
            return
        outstanding[json.dumps(msg['id'])] = msg['id']
        if msg['method'] in ('initialize', 'tools/list') + LISTS and not params.get('cursor'):
            learn['asked'][json.dumps(msg['id'])] = msg['method']
            if msg['method'] == 'initialize':
                child.awaiting_init = True
                learn['requested'] = params.get('protocolVersion')

    def watch_down(line):
        try:
            msg = json.loads(line)
        except ValueError:
            return
        if isinstance(msg, dict) and msg.get('method') in (HOLD_REQUEST, HOLD_NOTIFY):
            return msg
        if not isinstance(msg, dict) or 'method' in msg or 'id' not in msg:
            return
        if 'result' not in msg and 'error' not in msg:
            return
        token = json.dumps(msg['id'])
        outstanding.pop(token, None)
        method = learn['asked'].pop(token, None)
        if 'result' not in msg:
            return
        result = msg['result'] if isinstance(msg['result'], dict) else {}
        if method == 'initialize':
            child.awaiting_init = False
            learn['hello'] = result
        elif method and not result.get('nextCursor'):
            if method == 'tools/list':
                catalog['tools'] = result.get('tools', [])
            else:
                catalog[method] = result
            if method == 'tools/list' and not learn['saved']:
                learn_now()

    async def up():
        line = first_line
        while line:
            child.last_call = time.time()
            try:
                child.proc.stdin.write(line)
                await child.proc.stdin.drain()
            except OSError:
                child.connection_lost(child.proc)
                return
            line = await agent.readline()
            if line:
                watch_up(line)

    async def down():
        while line := await child.proc.stdout.readline():
            if not line.endswith(b'\n'):
                # An interrupted write is not a response. Never splice its
                # partial bytes onto the JSON-RPC error that follows.
                try:
                    json.loads(line)
                except ValueError:
                    return
                line += b'\n'
            hold = watch_down(line)
            if hold is not None:
                await child.handle_hold(hold, child.proc)
                continue
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()

    gw = Gateway(child, catalog)
    control = asyncio.create_task(gw.control_loop())
    watch_up(first_line)
    downs = asyncio.create_task(down())
    ups = asyncio.create_task(up())
    try:
        done, _ = await asyncio.wait({ups, downs, agent.lost}, return_when=asyncio.FIRST_COMPLETED)
        if downs in done or child.lost.is_set():
            child.connection_lost(child.proc)
            for rid in outstanding.values():
                emit({'id': rid, 'error': SESSION_LOST})
            return 1
        return 0
    finally:
        for task in (control, downs, ups):
            task.cancel()
        await asyncio.gather(control, downs, ups, return_exceptions=True)
        child.stay_awake = False
        await child.stop()
        learn_now()  # again at the end: lists the agent asked for later are kept too


async def serve(child):
    catalog = load_catalog(child.client, child.name, child.scope)
    agent = AgentInput(child)
    first_line = await agent.readline()
    if not first_line:
        return 0
    try:
        first = json.loads(first_line)
    except ValueError:
        first = None
    if not cached_session_possible(catalog, first):
        log(child.name, 'connecting directly for this session')
        return await pipe_session(child, first_line, catalog, agent)
    gw = Gateway(child, catalog)
    control = asyncio.create_task(gw.control_loop())

    async def respond(msg):
        rid = msg['id']
        try:
            emit({'id': rid, 'result': await gw.handle(msg)})
        except RPCError as exc:
            emit({'id': rid, 'error': exc.error})
        except asyncio.CancelledError:
            pass
        except Exception as exc:
            emit({'id': rid, 'error': {'code': -32603, 'message': str(exc) or type(exc).__name__}})
        finally:
            gw.tasks.pop(rid, None)

    pending_first = [first_line]
    try:
        while not child.lost.is_set() and (line := pending_first.pop() if pending_first else await agent.readline()):
            try:
                msg = json.loads(line)
            except ValueError:
                emit({'id': None, 'error': {'code': -32700, 'message': 'Invalid JSON'}})
                continue
            if not isinstance(msg, dict):
                continue
            if 'method' in msg and 'id' in msg:
                gw.tasks[msg['id']] = asyncio.create_task(respond(msg))
            elif 'method' in msg:
                await gw.handle_notification(msg)
            elif 'id' in msg:  # the agent answering a forwarded server request
                await gw.deliver_reply(msg)
    finally:
        control.cancel()
        tasks = list(gw.tasks.values())
        if child.lost.is_set():
            # Interrupt a blocked drain even if the server closed stdout only.
            # Completed calls still return their known replies.
            await child.stop()
        else:
            for task in tasks:
                task.cancel()
        await asyncio.gather(control, *tasks, return_exceptions=True)
        if child.proc is not None:
            await child.stop()
    return 1 if child.lost.is_set() else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description='SleepyRAM on-demand MCP gateway')
    ap.add_argument('--sleepy-ram', action='store_true', help='marker so configs can recognise this gateway')
    ap.add_argument('--client', default='unknown', help='the AI agent this entry belongs to')
    ap.add_argument('--name', required=True)
    ap.add_argument('--scope', default='', help='distinguishes same-named servers in different projects')
    ap.add_argument('--idle', type=int, default=600, help='seconds unused before the real server stops')
    ap.add_argument('--cursor-ttl', type=int, default=900, help='seconds to protect each live pagination cursor')
    ap.add_argument('--startup', type=int, default=120, help='seconds allowed for the real server to start')
    ap.add_argument('--refresh', action='store_true', help='rebuild the catalog and exit')
    ap.add_argument('--stateful', action='store_true', help='preserve session state after first use until disconnect')
    ap.add_argument('argv', nargs=argparse.REMAINDER)
    a = ap.parse_args(argv)
    real = a.argv[1:] if a.argv[:1] == ['--'] else a.argv
    if not real:
        ap.error('missing the real server command after --')
    child = Child(a.client, a.name, real, max(5, a.idle), a.startup, a.scope)
    child.cursor_ttl = min(86400, max(1, a.cursor_ttl))
    child.stateful = a.stateful
    if a.refresh:
        async def go():
            try:
                cat = await build_catalog(child)
                print('%s %d tools saved to %s' % (a.name, len(cat.get('tools') or []),
                                                   catalog_path(a.client, a.name, a.scope)))
            finally:
                await child.stop()
        try:
            asyncio.run(go())
        except RPCError:
            if not child.lost.is_set():
                raise
            return 1
        return 0
    try:
        return asyncio.run(serve(child))
    finally:
        # The executor has finished any in-flight heartbeat write by now.
        try:
            (state_dir() / 'gateways' / ('%d.json' % os.getpid())).unlink()
        except OSError:
            pass


if __name__ == '__main__':
    sys.exit(main())
