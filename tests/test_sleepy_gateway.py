"""End-to-end: a fake MCP server driven through the real gateway process."""
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

import psutil
import pytest

ROOT = Path(__file__).resolve().parents[1]
GATEWAY = ROOT / 'pcguvnah' / 'sleepy' / 'gateway.py'
FAKE = Path(__file__).with_name('sleepy_fixtures') / 'fake_server.py'


def gateway_argv(idle, *extra):
    return [sys.executable, '-E', '-B', str(GATEWAY), '--sleepy-ram', '--client', 'test', '--name', 'fake',
            '--idle', str(idle), *extra, '--', sys.executable, '-I', '-B', str(FAKE)]


def fake_env(home, extra_env=None):
    home = Path(home)
    return dict(os.environ, SLEEPY_RAM_HOME=str(home), FAKE_PIDFILE=str(home / 'fake.pid'),
                FAKE_EVENTS=str(home / 'events.txt'), **(extra_env or {}))


def refresh(home, extra_env=None):
    """What `sleepy refresh` does before apply: build the catalog once."""
    r = subprocess.run(gateway_argv(5, '--refresh'), env=fake_env(home, extra_env), capture_output=True,
                       timeout=60)
    assert r.returncode == 0, r.stderr


class Session:
    def __init__(self, home, idle=5, extra_env=None, prebuilt=True, stateful=False):
        self.home = Path(home)
        self.pidfile = self.home / 'fake.pid'
        self.events = self.home / 'events.txt'
        env = fake_env(home, extra_env)
        if prebuilt and not list((self.home / 'catalogs').glob('*.json')):
            refresh(home, extra_env)
        self.proc = subprocess.Popen(
            gateway_argv(idle, *(['--stateful'] if stateful else [])),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env)
        self.inbox = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()
        self.n = 0

    def _read(self):
        for line in self.proc.stdout:
            self.inbox.put(json.loads(line))

    def send(self, obj):
        self.proc.stdin.write((json.dumps({'jsonrpc': '2.0', **obj}) + '\n').encode())
        self.proc.stdin.flush()

    def call(self, method, params=None, timeout=30):
        self.n += 1
        rid = self.n
        self.send({'id': rid, 'method': method, 'params': params or {}})
        return self.wait(lambda m: m.get('id') == rid and 'method' not in m, timeout)

    def wait(self, pred, timeout=30):
        end = time.time() + timeout
        while time.time() < end:
            try:
                msg = self.inbox.get(timeout=0.2)
            except queue.Empty:
                continue
            if pred(msg):
                return msg
            self.other.append(msg)
        raise AssertionError('timed out waiting for a message')

    other = []

    def child_alive(self):
        try:
            pid = int(self.pidfile.read_text())
            return psutil.pid_exists(pid) and psutil.Process(pid).status() != psutil.STATUS_ZOMBIE
        except (OSError, ValueError, psutil.Error):
            return False

    def close(self):
        try:
            self.proc.stdin.close()
            self.proc.wait(10)
        except Exception:
            self.proc.kill()


def until(pred, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        if pred():
            return True
        time.sleep(0.2)
    return False


@pytest.fixture
def session(tmp_path):
    s = Session(tmp_path)
    s.other = []
    yield s
    s.close()


def init(s, caps=None):
    r = s.call('initialize', {'protocolVersion': '2025-11-25', 'capabilities': caps or {'sampling': {}},
                              'clientInfo': {'name': 'test', 'version': '1'}})
    s.send({'method': 'notifications/initialized'})
    return r


def test_catalog_then_sleep_then_wake(session):
    r = init(session)
    assert r['result']['capabilities']['tools']['listChanged'] is True
    assert 'on demand' in r['result']['instructions']
    tools = session.call('tools/list')['result']['tools']
    assert [t['name'] for t in tools][:2] == ['echo', 'ask']
    # the catalog was built by starting the server once; it must not stay running
    assert until(lambda: not session.child_alive(), 20)
    out = session.call('tools/call', {'name': 'echo', 'arguments': {'x': 1}})
    assert json.loads(out['result']['content'][0]['text']) == {'x': 1}
    assert session.child_alive()
    # idle window is 5 s
    assert until(lambda: not session.child_alive(), 25)


def test_stateful_catalog_is_lazy_but_session_survives_timeout_and_nap(tmp_path, monkeypatch):
    from pcguvnah.sleepy import control, request_nap, status
    monkeypatch.setenv('SLEEPY_RAM_HOME', str(tmp_path))
    monkeypatch.setattr(control, 'MIN_NAP_IDLE', 0)
    s = Session(tmp_path, idle=1, stateful=True)
    try:
        init(s)
        assert 'result' in s.call('tools/list')
        assert not s.child_alive()
        assert 'result' in s.call('tools/call', {'name': 'echo', 'arguments': {}})
        child = psutil.Process(int(s.pidfile.read_text()))
        assert until(lambda: status()['awake'] == 1)
        assert status()['gateways'][0]['mode'] == 'connected'
        request_nap('test', min_idle_seconds=0)
        time.sleep(3)
        assert child.is_running() and s.child_alive()
        assert 'result' in s.call('tools/call', {'name': 'echo', 'arguments': {}})
        assert child == psutil.Process(int(s.pidfile.read_text()))
    finally:
        s.close()
    assert until(lambda: not s.child_alive())


def test_heartbeat_nap_and_policy(session, tmp_path, monkeypatch):
    init(session)
    session.call('tools/call', {'name': 'echo', 'arguments': {}})
    assert session.child_alive()
    monkeypatch.setenv('SLEEPY_RAM_HOME', str(tmp_path))
    from pcguvnah.sleepy import control, request_nap, set_wake_policy, status
    monkeypatch.setattr(control, 'MIN_NAP_IDLE', 0)
    assert until(lambda: status()['awake'] == 1, 10)
    rec = status()['gateways'][0]
    assert rec['server'] == 'fake' and rec['child_pid'] and rec['rss_bytes'] > 0
    set_wake_policy('below_normal', 'test')
    assert until(lambda: status()['gateways'][0].get('priority') == 'below_normal', 10)
    request_nap('test', min_idle_seconds=0)
    assert until(lambda: not session.child_alive(), 8)
    assert until(lambda: status()['asleep'] == 1, 10)
    set_wake_policy('normal', 'test')


def test_sampling_goes_to_the_agent(session):
    init(session)
    session.n += 1
    rid = session.n
    session.send({'id': rid, 'method': 'tools/call', 'params': {'name': 'ask', 'arguments': {}}})
    req = session.wait(lambda m: m.get('method') == 'sampling/createMessage')
    session.send({'id': req['id'], 'result': {'role': 'assistant', 'content': {'type': 'text', 'text': 'hi'}}})
    out = session.wait(lambda m: m.get('id') == rid)
    assert json.loads(out['result']['content'][0]['text'])['content']['text'] == 'hi'
    assert '"sampling"' in session.events.read_text()  # agent capabilities reached the server


def test_progress_and_cancel_reach_the_server(session):
    init(session)
    session.n += 1
    rid = session.n
    session.send({'id': rid, 'method': 'tools/call',
                  'params': {'name': 'slow', 'arguments': {}, '_meta': {'progressToken': 'p1'}}})
    prog = session.wait(lambda m: m.get('method') == 'notifications/progress')
    assert prog['params']['progressToken'] == 'p1'
    session.send({'method': 'notifications/cancelled', 'params': {'requestId': rid}})
    assert until(lambda: 'cancelled' in session.events.read_text(), 8)


def test_tool_list_change_updates_catalog(session, tmp_path):
    init(session)
    session.call('tools/call', {'name': 'grow', 'arguments': {}})
    session.wait(lambda m: m.get('method') == 'notifications/tools/list_changed', 10)
    names = [t['name'] for t in session.call('tools/list')['result']['tools']]
    assert 'extra' in names
    cat = json.loads(next((tmp_path / 'catalogs').glob('*.json')).read_text())
    assert 'extra' in [t['name'] for t in cat['tools']]
    assert 'env' not in json.dumps(cat).lower() or 'FAKE_EVENTS' not in json.dumps(cat)


def test_gateway_exits_cleanly_and_removes_heartbeat(tmp_path):
    s = Session(tmp_path)
    s.other = []
    init(s)
    s.call('tools/call', {'name': 'echo', 'arguments': {}})
    assert until(lambda: list((tmp_path / 'gateways').glob('*.json')), 10)
    s.close()
    assert until(lambda: not s.child_alive(), 10)
    assert not list((tmp_path / 'gateways').glob('*.json'))


def test_policy_falls_back_when_its_owner_exits(session, tmp_path, monkeypatch):
    init(session)
    session.call('tools/call', {'name': 'echo', 'arguments': {}})
    monkeypatch.setenv('SLEEPY_RAM_HOME', str(tmp_path))
    from pcguvnah.sleepy import set_wake_policy, status
    owner = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])
    try:
        set_wake_policy('idle', 'test', owner_pid=owner.pid)
        assert until(lambda: status()['gateways'] and status()['gateways'][0].get('priority') == 'idle', 12)
    finally:
        owner.kill()
        owner.wait()
    assert until(lambda: status()['gateways'][0].get('priority') == 'normal', 12)
    assert status()['policy'] == 'normal'


def test_nap_floor_spares_a_recently_used_server(session, tmp_path, monkeypatch):
    init(session)
    session.call('tools/call', {'name': 'echo', 'arguments': {}})
    monkeypatch.setenv('SLEEPY_RAM_HOME', str(tmp_path))
    from pcguvnah.sleepy import request_nap
    rec = request_nap('test', min_idle_seconds=0)
    assert rec['min_idle_seconds'] == 60
    time.sleep(3)
    assert session.child_alive()


def test_new_protocol_connects_directly(tmp_path):
    s = Session(tmp_path)
    s.other = []
    try:
        r = s.call('initialize', {'protocolVersion': '2026-07-28', 'capabilities': {},
                                  'clientInfo': {'name': 'test', 'version': '1'}})
        assert r['result']['protocolVersion'] == '2026-07-28'  # the real server's own answer
        assert 'on demand' not in r['result'].get('instructions', '')
        assert s.child_alive()
        tools = s.call('tools/list')['result']['tools']
        assert len(tools) == 4
        time.sleep(7)  # past the idle window: a direct session stays connected
        assert s.child_alive()
    finally:
        s.close()


def test_paged_resources_and_subscription_keep_server_up(session):
    init(session)
    res = session.call('resources/list')['result']['resources']
    assert [r['uri'] for r in res] == ['fake://a', 'fake://b']
    session.call('resources/subscribe', {'uri': 'fake://a'})
    time.sleep(8)  # idle window is 5 s
    assert session.child_alive()
    session.call('resources/unsubscribe', {'uri': 'fake://a'})
    assert until(lambda: not session.child_alive(), 25)


def test_whole_process_tree_stops(tmp_path):
    marker = tmp_path / 'grandchild.pid'
    s = Session(tmp_path, extra_env={'FAKE_GRANDCHILD': str(marker)})
    s.other = []
    try:
        init(s)
        s.call('tools/call', {'name': 'echo', 'arguments': {}})
        assert until(lambda: marker.exists() and marker.read_text().strip(), 10)
        gpid = int(marker.read_text())
        assert psutil.pid_exists(gpid)
        assert until(lambda: not psutil.pid_exists(gpid), 30)
    finally:
        s.close()


def test_cancel_during_cold_start_leaves_nothing_running(tmp_path):
    s = Session(tmp_path, extra_env={'FAKE_SLOW_START': '3'})
    s.other = []
    try:
        init(s)
        assert not s.child_alive()
        s.n += 1
        rid = s.n
        s.send({'id': rid, 'method': 'tools/call', 'params': {'name': 'echo', 'arguments': {}}})
        time.sleep(1)
        s.send({'method': 'notifications/cancelled', 'params': {'requestId': rid}})
        time.sleep(4)
        assert not s.child_alive()
        out = s.call('tools/call', {'name': 'echo', 'arguments': {'again': 1}}, timeout=40)
        assert json.loads(out['result']['content'][0]['text']) == {'again': 1}
    finally:
        s.close()


def test_first_session_pipes_then_learns_a_cached_handshake(tmp_path):
    s = Session(tmp_path, prebuilt=False)
    s.other = []
    try:
        r = init(s)
        assert 'on demand' not in r['result'].get('instructions', '')  # the real server answered
        assert s.child_alive()
        s.call('tools/list')
        s.call('resources/list')
    finally:
        s.close()
    assert until(lambda: not s.child_alive(), 10)
    s2 = Session(tmp_path, prebuilt=False)
    s2.other = []
    try:
        r = init(s2)
        assert 'on demand' in r['result']['instructions']
        assert not s2.child_alive()
        assert len(s2.call('tools/list')['result']['tools']) == 4
    finally:
        s2.close()


def test_second_window_sleeps_while_the_first_is_still_connected(tmp_path):
    s = Session(tmp_path, prebuilt=False)
    s.other = []
    try:
        init(s)
        s.call('tools/list')  # the handshake is saved now, not when this session ends
        s2 = Session(tmp_path, prebuilt=False)
        s2.other = []
        try:
            r = init(s2)
            assert 'on demand' in r['result']['instructions']  # served from the saved catalog
        finally:
            s2.close()
        assert s.child_alive()
    finally:
        s.close()


def test_modern_first_frame_reaches_the_server(tmp_path):
    s = Session(tmp_path)
    s.other = []
    try:
        r = s.call('server/discover', {'_meta': {'io.modelcontextprotocol/protocolVersion': '2026-07-28'}})
        assert r['result']['supportedVersions'] == ['2026-07-28']
    finally:
        s.close()


def test_server_answering_a_different_version_fails_closed(tmp_path):
    refresh(tmp_path)  # handshake learned: 2025-11-25
    s = Session(tmp_path, extra_env={'FAKE_PROTO': '2025-06-18'})
    s.other = []
    try:
        init(s)
        out = s.call('tools/call', {'name': 'echo', 'arguments': {}})
        assert 'restart the AI agent' in out['error']['message']
    finally:
        s.close()
    cat = json.loads(next((tmp_path / 'catalogs').glob('*.json')).read_text())
    assert '2025-11-25' not in cat['handshakes']


@pytest.fixture
def live_lists(tmp_path, monkeypatch, request):
    # Set SLEEPY_TEST_BINARY to exercise the Windows gateway with the same fixture.
    binary = os.environ.get('SLEEPY_TEST_BINARY')
    if binary:
        original = gateway_argv
        monkeypatch.setattr(sys.modules[__name__], 'gateway_argv',
                            lambda idle, *extra: [binary, *original(idle, *extra)[4:]])
    if hasattr(request, 'param'):
        command = gateway_argv
        monkeypatch.setattr(sys.modules[__name__], 'gateway_argv',
                            lambda idle, *extra: command(idle, '--cursor-ttl', str(request.param), *extra))
    refresh(tmp_path)
    catalog = next((tmp_path / 'catalogs').glob('*.json'))
    data = json.loads(catalog.read_text())
    data.pop('resources/list', None)  # force live pages instead of aggregated discovery
    catalog.write_text(json.dumps(data))
    s = Session(tmp_path, idle=1)
    s.other = []
    try:
        init(s)
        yield s
    finally:
        s.close()


def test_live_cursor_pins_until_last_page(live_lists):
    s = live_lists
    page = s.call('resources/list')['result']
    pid = s.pidfile.read_text()
    (s.home / 'nap.json').write_text(json.dumps({'requested_at': time.time(), 'min_idle_seconds': 0}))
    time.sleep(7)  # longer than the Python gateway's five-second minimum
    assert s.child_alive()
    last = s.call('resources/list', {'cursor': page['nextCursor']})['result']
    assert last['resources'][0]['uri'] == 'fake://b'
    assert s.pidfile.read_text() == pid
    assert until(lambda: not s.child_alive())


def test_handle_survives_cancel_without_tool_result(live_lists):
    s = live_lists
    s.send({'method': 'tools/call', 'id': 42, 'params': {'name': 'open_slow'}})
    assert until(lambda: s.events.exists() and 'hold sent' in s.events.read_text())
    pid = s.pidfile.read_text()
    s.send({'method': 'notifications/cancelled', 'params': {'requestId': 42}})
    assert until(lambda: 'cancelled' in s.events.read_text())
    (s.home / 'nap.json').write_text(json.dumps({'requested_at': time.time(), 'min_idle_seconds': 0}))
    time.sleep(7)  # longer than the Python gateway's five-second minimum
    assert s.child_alive()
    assert 'result' in s.call('tools/call', {'name': 'close_handle'})
    assert s.pidfile.read_text() == pid
    assert until(lambda: not s.child_alive())


@pytest.mark.parametrize('live_lists', [7], indirect=True)
def test_abandoned_cursor_expires_and_can_restart(live_lists):
    s = live_lists
    page = s.call('resources/list')['result']
    time.sleep(5.5)
    assert s.child_alive()
    assert until(lambda: not s.child_alive(), 6)
    late = s.call('resources/list', {'cursor': page['nextCursor']})
    assert 'first page' in late['error']['message']
    assert not s.child_alive()
    fresh = s.call('resources/list')['result']
    assert fresh['nextCursor'] == page['nextCursor']
    assert 'result' in s.call('resources/list', {'cursor': fresh['nextCursor']})


@pytest.mark.parametrize('live_lists', [2], indirect=True)
def test_cursor_expiry_preserves_subscription(live_lists):
    s = live_lists
    assert 'result' in s.call('resources/subscribe', {'uri': 'fake://a'})
    page = s.call('resources/list')['result']
    pid = s.pidfile.read_text()
    time.sleep(7)
    assert s.child_alive()
    assert 'first page' in s.call('resources/list', {'cursor': page['nextCursor']})['error']['message']
    assert s.pidfile.read_text() == pid
    assert 'result' in s.call('resources/unsubscribe', {'uri': 'fake://a'})
    assert until(lambda: not s.child_alive())


def _nap(s):
    (s.home / 'nap.json').write_text(json.dumps({'requested_at': time.time(), 'min_idle_seconds': 0}))


def _reason(s, expected, timeout=7):
    # Windows venv launchers can start a second interpreter with its own PID.
    # Accept only the gateway or a direct child in this test's private profile.
    path = s.home / 'gateways' / f'{s.proc.pid}.json'
    def observed():
        nonlocal path
        if not path.exists() and not os.environ.get('SLEEPY_TEST_BINARY'):
            for child in psutil.Process(s.proc.pid).children():
                candidate = s.home / 'gateways' / f'{child.pid}.json'
                if candidate.exists():
                    path = candidate
                    break
        try:
            text = path.read_text(encoding='utf8')
            record = json.loads(text)
        except (OSError, ValueError):
            return False
        assert 'private-fixture' not in text and 'fake://' not in text
        return record.get('awake_reason') == expected
    assert until(observed, timeout), expected
    return json.loads(path.read_text(encoding='utf8'))


def _guard(s, name, key='private-fixture-A'):
    return s.call('tools/call', {'name': name, 'arguments': {'key': key}}, timeout=12)


def test_guard_two_handles_overlap_and_last_release_allows_sleep(live_lists):
    s = live_lists
    assert 'result' in _guard(s, 'guard_open')
    _reason(s, 'protected')
    pid = s.pidfile.read_text()
    # Submit a nap while a second resource is opening. Its sibling must stay live.
    s.send({'method': 'tools/call', 'id': 83, 'params': {'name': 'guard_open',
            'arguments': {'key': 'private-fixture-B'}}})
    _nap(s)
    assert 'result' in s.wait(lambda r: r.get('id') == 83, timeout=10)
    assert 'result' in _guard(s, 'guard_close')
    _nap(s)
    time.sleep(5.6)
    assert s.child_alive() and s.pidfile.read_text() == pid
    _reason(s, 'protected')
    assert 'result' in _guard(s, 'guard_close', 'private-fixture-B')
    assert until(lambda: not s.child_alive())
    assert 'result' in s.call('tools/call', {'name': 'echo'})
    assert s.pidfile.read_text() != pid
    assert not any('private-fixture-' in json.dumps(msg) for msg in s.other)


def test_guard_cancelled_open_only_releases_after_cleanup(live_lists):
    s = live_lists
    s.send({'method': 'tools/call', 'id': 84, 'params': {'name': 'guard_cancel',
            'arguments': {'key': 'private-fixture-cancel'}}})
    assert until(lambda: 'reserved private-fixture-cancel' in s.events.read_text())
    pid = s.pidfile.read_text()
    _reason(s, 'request')
    s.send({'method':'notifications/cancelled', 'params': {'requestId':84}})
    assert until(lambda: 'cleanup pending' in s.events.read_text())
    _nap(s)
    _reason(s, 'protected')
    time.sleep(5.6)
    assert s.child_alive() and s.pidfile.read_text() == pid
    Path(str(s.events) + '.clean').touch()
    assert until(lambda: 'released private-fixture-cancel' in s.events.read_text())
    assert until(lambda: not s.child_alive())


def test_guard_failed_open_releases_after_cleanup(live_lists):
    s = live_lists
    assert 'error' in _guard(s, 'guard_failed')
    log = s.events.read_text()
    assert log.index('reserved') < log.index('cleanup complete') < log.index('released')
    assert until(lambda: not s.child_alive())


def test_guard_ambiguous_message_prevents_automatic_and_forced_sleep(live_lists):
    s = live_lists
    assert 'result' in s.call('tools/call', {'name':'ambiguous'})
    _reason(s, 'protected')
    _nap(s)
    time.sleep(5.6)
    assert s.child_alive()


def test_guard_reasons_follow_live_holds_without_raw_values(live_lists):
    s = live_lists
    page = s.call('resources/list')['result']
    row = _reason(s, 'page')
    assert 880 <= row['next_page_seconds'] <= 900
    assert page['nextCursor'] not in json.dumps(row)
    assert 'result' in s.call('resources/subscribe', {'uri':'fake://private-fixture'})
    _reason(s, 'subscription')
    assert 'result' in s.call('resources/unsubscribe', {'uri':'fake://private-fixture'})
    _reason(s, 'page')
    assert 'result' in s.call('resources/list', {'cursor': page['nextCursor']})
    assert until(lambda: not s.child_alive())


def test_barrier_race_does_not_open_unprotected(live_lists):
    s = live_lists
    assert 'result' in _guard(s, 'deferred_open')
    pid = s.pidfile.read_text()
    # Wake the worker and request shutdown together, after the parent call
    # has already completed. Either shutdown wins or a protected open wins.
    Path(str(s.events) + '.go').touch()
    _nap(s)
    ack = 'background open acknowledged'
    assert until(lambda: ack in s.events.read_text() or not s.child_alive(), 5)
    if ack in s.events.read_text():
        time.sleep(1.6)
        assert s.child_alive() and s.pidfile.read_text() == pid
        _reason(s, 'protected')
        assert 'result' in _guard(s, 'guard_close')
        _nap(s)
        assert until(lambda: not s.child_alive())
    else:
        assert not s.child_alive()
    assert 'result' in _guard(s, 'echo')


def test_barrier_server_prompt_outlives_original_request(live_lists):
    s = live_lists
    s.send({'method':'tools/call','id':88,'params':{'name':'orphan_prompt'}})
    msg = s.wait(lambda m:m.get('method') == 'sampling/createMessage', 8)
    assert 'result' in s.wait(lambda m:m.get('id') == 88, 8)
    _nap(s)
    _reason(s,'request')
    time.sleep(5.6)
    assert s.child_alive()
    s.send({'id':msg['id'],'result':{'role':'assistant','content':{'type':'text','text':'ok'}}})
    assert until(lambda: not s.child_alive())


@pytest.mark.skipif(not os.environ.get('SLEEPY_TEST_BINARY'), reason='Windows per-process user controls')
def test_barrier_user_hold_is_independent_from_handle(live_lists):
    s = live_lists
    assert 'result' in _guard(s, 'guard_open')
    order = s.home / 'orders' / f'{s.proc.pid}.json'
    order.parent.mkdir(exist_ok=True)
    order.write_text(json.dumps({'at':time.time(),'keep_until':time.time()+900,'sleep':False}))
    _reason(s,'user')
    assert 'result' in _guard(s,'guard_close')
    order.write_text(json.dumps({'at':time.time(),'sleep':True}))
    _nap(s)
    time.sleep(2)
    assert s.child_alive()
    _reason(s,'user')
    order.write_text(json.dumps({'at':time.time(),'keep_until':0,'sleep':False}))
    assert until(lambda:not s.child_alive())


@pytest.mark.parametrize('stateful', [False, True])
def test_safety_startup_direct_or_kept(tmp_path, monkeypatch, stateful):
    binary = os.environ.get('SLEEPY_TEST_BINARY')
    if binary:
        original = gateway_argv
        monkeypatch.setattr(sys.modules[__name__], 'gateway_argv',
                            lambda idle, *extra: [binary, *original(idle, *extra)[4:]])
    s = Session(tmp_path, idle=1, prebuilt=stateful, stateful=stateful)
    s.other = []
    try:
        init(s)
        assert 'result' in _guard(s, 'guard_open')
        assert 'result' in _guard(s, 'guard_close')
        _reason(s, 'kept' if stateful else 'connected')
        _nap(s)
        time.sleep(1.8)
        assert s.child_alive()
        assert not any('private-fixture-' in json.dumps(msg) for msg in s.other)
    finally:
        s.close()


@pytest.mark.parametrize('live_lists', [8], indirect=True)
def test_two_cursor_deadlines_and_retry(live_lists):
    s = live_lists
    assert s.call('resources/list')['result']['nextCursor'] == 'p2'
    pid = s.pidfile.read_text()
    time.sleep(4)
    assert s.call('resources/list', {'second': True})['result']['nextCursor'] == 'other'
    assert 'error' in s.call('resources/list', {'cursor': 'p2', 'fail': True})
    (s.home / 'nap.json').write_text(json.dumps({'requested_at': time.time(), 'min_idle_seconds': 0}))
    time.sleep(5)
    late = s.call('resources/list', {'cursor': 'p2'})
    assert 'first page' in late['error']['message']
    assert s.call('resources/list', {'cursor': 'other'})['result']['nextCursor'] == 'last'
    assert s.call('resources/list', {'cursor': 'last'})['result']['resources'][0]['name'] == 'last'
    assert s.pidfile.read_text() == pid
    assert until(lambda: not s.child_alive())
