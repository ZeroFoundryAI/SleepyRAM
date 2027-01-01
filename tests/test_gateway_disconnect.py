"""An interrupted write may already have committed. Exercise the real stdio boundary."""
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import threading
import time

PROTOCOL = '2025-11-25'
PRIVATE = 'fixture-restricted-value'
HOLD = 'zerofoundry.ai/sleepyram/hold'


def worker():
    """A local test server. Never kill a PID or touch an installed connection."""
    root = Path(os.environ['SLEEPY_RAM_HOME'])

    def log(name):
        with (root / name).open('a', encoding='ascii') as file:
            file.write('once\n')

    def send(**msg):
        print(json.dumps({'jsonrpc': '2.0', **msg}), flush=True)

    log('starts')
    for line in sys.stdin:
        msg = json.loads(line)
        if 'id' not in msg:
            continue
        method = msg['method']
        params = msg.get('params', {})
        if method == 'initialize':
            result = {'protocolVersion': params['protocolVersion'],
                      'serverInfo': {'name': 'fixture', 'version': '1'},
                      'capabilities': {'tools': {}, 'resources': {'subscribe': True}}}
        elif method == 'tools/list':
            result = {'tools': [{'name': name, 'inputSchema': {'type': 'object'}}
                                for name in ('record', 'wait', 'open', 'idle', 'read')]}
        elif method == 'resources/list':
            result = {'resources': []}
            if not params.get('cursor'):
                result['nextCursor'] = PRIVATE
        elif method == 'tools/call':
            name = params['name']
            if name == 'wait':
                log('pending')
                continue
            if name == 'record':
                log('writes')
                if params['arguments'].get('inherit'):
                    # The worker dies, but a helper still owns its output pipe.
                    subprocess.Popen([sys.executable, '-I', '-B', __file__, '--keep-stdout'],
                                     stdin=subprocess.DEVNULL, stdout=sys.stdout,
                                     stderr=subprocess.DEVNULL)
                    deadline = time.monotonic() + 5
                    while not (root / 'inherited').exists() and time.monotonic() < deadline:
                        time.sleep(.025)
                return 17
            if name == 'open':
                send(method=HOLD, id='barrier', params={'key': PRIVATE, 'active': True})
                ack = json.loads(next(sys.stdin))
                assert ack['id'] == 'barrier' and ack['result']['active'] is True
            result = {'content': [{'type': 'text', 'text': 'ok'}]}
            if name == 'idle':
                # Acknowledge the last call before crashing, with no pending RPC.
                send(id=msg['id'], result=result)
                deadline = time.monotonic() + 15
                while not (root / 'exit-now').exists():
                    if time.monotonic() > deadline:
                        raise TimeoutError('fixture trigger timed out')
                    time.sleep(.025)
                return 17
        else:
            result = {}
        send(id=msg['id'], result=result)
    return 0


if __name__ == '__main__':
    if sys.argv[-1] == '--keep-stdout':
        home = Path(os.environ['SLEEPY_RAM_HOME'])
        with socket.socket() as server:
            server.bind(('127.0.0.1', 0))
            server.listen()
            ready = home / 'inherited'
            ready.with_suffix('.tmp').write_text(str(server.getsockname()[1]))
            ready.with_suffix('.tmp').replace(ready)
            deadline = time.monotonic() + 16
            while not (home / 'release').exists() and time.monotonic() < deadline:
                time.sleep(.025)
        raise SystemExit(0)
    raise SystemExit(worker())


import pytest


class Client:
    server_script = Path(__file__).resolve()

    def __init__(self, home, cached, mode, idle=60):
        binary = os.environ.get('SLEEPY_TEST_BINARY')
        entry = [str(Path(binary).resolve(strict=True))] if binary else [
            sys.executable, '-E', '-B', str(Path(__file__).resolve().parents[1] / 'pcguvnah/sleepy/gateway.py')]
        cmd = [*entry, '--sleepy-ram', '--name', 'fixture', '--client', 'test', '--idle', str(idle)]
        if mode == 'kept':
            cmd.append('--stateful')
        server = ['--', sys.executable, '-I', '-B', str(self.server_script)]
        env = os.environ.copy()
        for key in ('TEMP', 'TMP', 'TMPDIR', 'USERPROFILE', 'HOME', 'APPDATA', 'LOCALAPPDATA',
                    'CODEX_HOME', 'XDG_CONFIG_HOME', 'SLEEPY_RAM_HOME'):
            env[key] = str(home)
        self.starts = home / 'starts'
        if cached:
            subprocess.run([*cmd, '--refresh', *server], env=env, cwd=home, check=True,
                           capture_output=True, timeout=30)
            self.starts.unlink()
            if mode == 'page':
                # Request a live cursor rather than the discovery snapshot.
                catalog, = (home / 'catalogs').glob('*.json')
                data = json.loads(catalog.read_bytes())
                data.pop('resources/list', None)
                catalog.write_text(json.dumps(data), encoding='utf8')
        self.proc = subprocess.Popen([*cmd, *server], env=env, cwd=home, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.lines = queue.Queue()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self):
        for line in self.proc.stdout:
            self.lines.put(line)
        self.lines.put(None)

    def send(self, method, rid=None, **params):
        msg = {'jsonrpc': '2.0', 'method': method, 'params': params}
        if rid is not None:
            msg['id'] = rid
        self.proc.stdin.write(json.dumps(msg).encode() + b'\n')
        self.proc.stdin.flush()

    def call(self, method, rid, **params):
        self.send(method, rid, **params)
        line = self.lines.get(timeout=15)
        assert line, 'gateway closed before setup finished'
        reply = json.loads(line)
        assert reply.get('id') == rid and 'result' in reply, reply
        return reply['result']

    def setup(self, cached, mode):
        self.call('initialize', 1, protocolVersion=PROTOCOL, capabilities={},
                  clientInfo={'name': 'fixture', 'version': '1'})
        self.send('notifications/initialized')
        # Windows keeps an explicitly stateful process connected from initialization.
        if mode != 'kept' or not os.environ.get('SLEEPY_TEST_BINARY'):
            assert self.starts.exists() == (not cached)
        if mode != 'initial':
            assert self.call('tools/list', 2)['tools']
        if mode == 'subscription':
            self.call('resources/subscribe', 3, uri='fixture://' + PRIVATE)
        if mode == 'page':
            assert self.call('resources/list', 3)['nextCursor'] == PRIVATE
        if mode == 'handle':
            self.call('tools/call', 3, name='open', arguments={})

    def finish(self, expected):
        # Leave stdin open on crashes. Waiting for client EOF would mask a stalled session.
        code = self.proc.wait(timeout=12)
        self.reader.join(3)
        assert not self.reader.is_alive()
        replies = []
        while (line := self.lines.get_nowait()) is not None:
            replies.append(json.loads(line))
        stderr = self.proc.stderr.read().decode(errors='replace')
        assert PRIVATE not in stderr + json.dumps(replies)
        assert 'Traceback' not in stderr and 'panicked' not in stderr
        assert self.starts.read_text().splitlines() == ['once']
        if expected is None:
            assert code == 0 and not replies, (code, replies, stderr)
            return
        assert code != 0 and 'reconnect' in stderr.lower(), (code, stderr)
        assert len(replies) == len(expected) and {r['id'] for r in replies} == expected, replies
        for reply in replies:
            assert reply['jsonrpc'] == '2.0' and 'result' not in reply
            assert reply['error']['code'] == -32603
            text = reply['error']['message'].lower()
            assert 'outcome' in text and 'unknown' in text, text

    def close(self):
        if not self.proc.stdin.closed:
            self.proc.stdin.close()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(timeout=5)
        self.reader.join(3)
        self.proc.stdout.close()
        self.proc.stderr.close()


@pytest.mark.parametrize('cached', [False, True], ids=['fresh', 'cached'])
@pytest.mark.parametrize('mode', ['initial', 'ordinary', 'kept', 'page', 'subscription', 'handle'])
@pytest.mark.parametrize('event', ['write', 'idle'])
def test_unexpected_disconnect(tmp_path, cached, mode, event):
    client = Client(tmp_path, cached, mode)
    try:
        client.setup(cached, mode)
        if event == 'write':
            expected = {'write'}
            if mode == 'kept':
                # A second outstanding RPC must also be settled exactly once.
                client.send('tools/call', 40, name='wait', arguments={})
                expected.add(40)
                deadline = time.monotonic() + 10
                while not (tmp_path / 'pending').exists():
                    assert time.monotonic() < deadline, 'first call was not forwarded'
                    time.sleep(.025)
            client.send('tools/call', 'write', name='record', arguments={'value': PRIVATE})
            client.finish(expected)
            assert (tmp_path / 'writes').read_text().splitlines() == ['once']
        else:
            client.call('tools/call', 4, name='idle', arguments={})
            (tmp_path / 'exit-now').touch()
            client.finish(set())
            assert not (tmp_path / 'writes').exists()
    finally:
        client.close()


@pytest.mark.parametrize('cached', [False, True], ids=['fresh', 'cached'])
def test_worker_dies_with_inherited_stdout(tmp_path, cached):
    client = Client(tmp_path, cached, 'ordinary')
    try:
        client.setup(cached, 'ordinary')
        client.send('tools/call', 'write', name='record', arguments={'value': PRIVATE, 'inherit': True})
        client.finish({'write'})
        assert (tmp_path / 'inherited').exists()
        assert (tmp_path / 'writes').read_text().splitlines() == ['once']
        if sys.platform == 'win32':
            # A gateway error alone cannot prove a tunnel helper is gone.
            port = int((tmp_path / 'inherited').read_text())
            with socket.socket() as probe:
                probe.settimeout(3)
                with pytest.raises(ConnectionRefusedError):
                    probe.connect(('127.0.0.1', port))
    finally:
        (tmp_path / 'release').touch()
        client.close()


@pytest.mark.parametrize('cached', [False, True], ids=['fresh', 'cached'])
def test_client_shutdown_is_not_a_crash(tmp_path, cached):
    client = Client(tmp_path, cached, 'kept')
    try:
        client.setup(cached, 'kept')
        client.call('tools/call', 4, name='read', arguments={})
        client.proc.stdin.close()
        client.finish(None)
    finally:
        client.close()
