"""Loopback-only TCP tests with no hold extension or installed servers."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import time


def listener():
    with socket.socket() as server:
        server.bind(('127.0.0.1', 0))
        server.listen()
        print(server.getsockname()[1], flush=True)
        if sys.stdin.readline().strip() == 'accept':
            server.settimeout(8)
            with server.accept()[0] as conn:
                conn.sendall(b'ok')


def worker():
    (Path(os.environ['SLEEPY_RAM_HOME']) / 'starts').touch()
    helper = conn = None
    try:
        for line in sys.stdin:
            msg = json.loads(line)
            if 'id' not in msg:
                continue
            params = msg.get('params', {})
            if msg['method'] == 'initialize':
                out = dict(protocolVersion=params['protocolVersion'], capabilities={'tools': {}},
                           serverInfo=dict(name='fixture', version='1'))
            elif msg['method'] == 'tools/list':
                out = dict(tools=[dict(name=n, inputSchema=dict(type='object'))
                                  for n in ('listen', 'connect', 'close', 'ping')])
            elif msg['method'] == 'tools/call':
                out = dict(content=[], worker=os.getpid())
                if params['name'] == 'listen':
                    helper = subprocess.Popen([sys.executable, '-I', '-B', __file__, 'listener'],
                                              stdin=subprocess.PIPE, stdout=subprocess.PIPE)
                    out['port'] = int(helper.stdout.readline())
                elif params['name'] == 'connect':
                    conn = socket.create_connection(('127.0.0.1', params['arguments']['port']), timeout=8)
                    conn.sendall(b'1')
                elif params['name'] == 'close':
                    if helper:
                        helper.communicate(b'accept\n', timeout=10)
                        assert helper.returncode == 0
                        helper = None
                    if conn:
                        conn.sendall(b'2')
                        conn.close()
            else:
                out = {}
            print(json.dumps(dict(jsonrpc='2.0', id=msg['id'], result=out)), flush=True)
    finally:
        if conn:
            conn.close()
        if helper:
            helper.kill()
            helper.wait()


if __name__ == '__main__':
    listener() if sys.argv[-1] == 'listener' else worker()
    sys.exit()


import pytest
from test_gateway_disconnect import Client


class SocketClient(Client):
    server_script = Path(__file__).resolve()

    def wait_reason(self, home, reason):
        folder = home / 'gateways'
        deadline = time.monotonic() + 18
        last = {}
        while time.monotonic() < deadline:
            assert self.proc.poll() is None
            try:
                beat = next(folder.glob('*.json'), None)
                if beat:
                    last = json.loads(beat.read_bytes())
                if last.get('awake_reason') == reason:
                    return last
            except (OSError, ValueError):
                pass
            time.sleep(.1)
        pytest.fail(f'Expected {reason}, last heartbeat {last}')


@pytest.mark.parametrize('kind', ['listen', 'connect'])
def test_tcp_defers_sleep_only_until_close(tmp_path, kind):
    with socket.socket() as server:
        server.bind(('127.0.0.1', 0))
        server.listen()
        server.settimeout(8)
        client = SocketClient(tmp_path, True, 'plain', idle=5)
        try:
            client.setup(True, 'plain')
            opened = client.call('tools/call', 3, name=kind, arguments={'port': server.getsockname()[1]})
            beat = client.wait_reason(tmp_path, 'connection')
            assert beat['child_pid']  # A virtual environment can add a launcher process.
            assert '127.0.0.1' not in json.dumps(beat)
            channel = (socket.create_connection(('127.0.0.1', opened['port']), timeout=8)
                       if kind == 'listen' else server.accept()[0])
            with channel:
                channel.settimeout(8)
                if kind == 'connect':
                    assert channel.recv(1) == b'1'
                result = client.call('tools/call', 4, name='close', arguments={})
                assert result['worker'] == opened['worker']
                assert channel.makefile('rb').read() == (b'ok' if kind == 'listen' else b'2')
            client.wait_reason(tmp_path, 'asleep')
            assert client.call('tools/call', 5, name='ping', arguments={})['worker'] != opened['worker']
        finally:
            client.close()


@pytest.mark.parametrize('failure', ['table', 'denied', 'tree'])
def test_python_rechecks_unavailable_tcp_status(monkeypatch, failure):
    """A failed connection snapshot is neither an idle signal nor a live socket."""
    import asyncio
    from types import SimpleNamespace
    from unittest.mock import AsyncMock, Mock

    import psutil
    from pcguvnah.sleepy import gateway

    async def run():
        child = gateway.Child('test', 'fixture', [], 5, 10)
        child.proc = SimpleNamespace(pid=1, returncode=None)
        child.stop = AsyncMock()
        helper = Mock()
        error = psutil.AccessDenied() if failure == 'denied' else RuntimeError('GetExtendedTcpTable failed')
        helper.net_connections.side_effect = [error, []] if failure != 'tree' else [[]]
        root = Mock()
        root.net_connections.return_value = []
        snapshot = Mock(side_effect=[[] if failure == 'tree' else [root, helper], [root, helper]])
        monkeypatch.setattr(gateway, 'tree', snapshot)

        assert not await child.nap(0)
        child.stop.assert_not_awaited()
        assert child.awake_reason() == ('checking', None)
        assert child.timer and not child.timer.cancelled()
        child.timer.cancel()
        assert await child.nap(0, child.stamp)
        child.stop.assert_awaited_once()
        assert not child.checking_tcp

    asyncio.run(run())
