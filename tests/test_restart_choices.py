"""End-to-end tests for the Windows setup choices using a disposable profile."""
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import queue
import time
import tomllib

import pytest


def worker():
    for line in sys.stdin:
        m = json.loads(line)
        if 'id' not in m:
            continue
        caps = {'tools': {}}
        if os.environ.get('DECLARE'):
            caps['experimental'] = {'ai.zerofoundry.sleepyram/stateless': json.loads(os.environ['DECLARE'])}
        if m['method'] == 'initialize':
            result = {'capabilities': caps, 'serverInfo': {'name': 'sample', 'version': '1'},
                      'protocolVersion': m['params']['protocolVersion']}
        elif m['method'] == 'tools/list':
            result = {'tools': [{'name': 'read', 'inputSchema': {'type': 'object'}}]}
        else:
            result = {'content': [{'type': 'text', 'text': str(os.getpid())}]}
        print(json.dumps({'jsonrpc': '2.0', 'id': m['id'], 'result': result}), flush=True)


@pytest.mark.skipif(not os.environ.get('SLEEPY_TEST_BINARY'), reason='needs Windows build')
@pytest.mark.parametrize('mode,declare,edited,sleep', [
    ('reviewed', '', False, True), ('automatic', '', False, False),
    ('automatic', 'true', False, True), ('automatic', '"true"', False, False),
    ('reviewed', 'false', False, False), ('connected', 'true', False, False),
    ('reviewed', 'true', True, False),
])
def test_choice(tmp_path, mode, declare, edited, sleep):
    exe = os.environ['SLEEPY_TEST_BINARY']
    env = dict(os.environ)
    for k in 'USERPROFILE HOME TEMP TMP APPDATA LOCALAPPDATA'.split():
        env[k] = str(tmp_path)
    env.update(CODEX_HOME=str(tmp_path / '.codex'), SLEEPY_RAM_HOME=str(tmp_path / 'app'),
               XDG_CONFIG_HOME=str(tmp_path / '.config'), DECLARE=declare)
    config = tmp_path / '.codex/config.toml'
    config.parent.mkdir()
    config.write_text('[mcp_servers.sample]\ncommand=' + json.dumps(sys.executable)
                      + '\nargs=' + json.dumps(['-I', '-B', str(Path(__file__).resolve())]) + '\n')
    def cli(*args):
        return json.loads(subprocess.check_output([exe, *args], env=env, cwd=tmp_path, timeout=10))
    original = config.read_bytes()
    assert cli('scan')[0]['mode'] == 'direct' and config.read_bytes() == original
    cli('apply', '--agent', 'codex', '--server', 'sample', '--sleep-mode', mode, '--idle', '5', '--yes')
    if edited:
        with config.open('a') as f:
            f.write('\n[mcp_servers.sample.env]\nCHANGED="true"\n')
    saved = tomllib.loads(config.read_text())['mcp_servers']['sample']
    with subprocess.Popen([saved['command'], *saved['args']], env=env, cwd=tmp_path, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as child:
        replies = queue.Queue()
        def read():
            for line in child.stdout:
                replies.put(json.loads(line))
        threading.Thread(target=read, daemon=True).start()
        def call(i, method, **params):
            child.stdin.write(json.dumps(dict(jsonrpc='2.0', method=method, params=params,
                                              **({'id': i} if i else {}))) + '\n')
            child.stdin.flush()
            if i:
                return replies.get(timeout=15)['result']
        try:
            call(1, 'initialize', protocolVersion='2025-06-18', capabilities={},
                 clientInfo={'name': 'sample', 'version': '1'})
            call(None, 'notifications/initialized')
            call(2, 'tools/list')
            pid = call(3, 'tools/call', name='read', arguments={})['content'][0]['text']
            cli('nap', '--min-idle', '0')
            time.sleep(6)
            after = call(4, 'tools/call', name='read', arguments={})['content'][0]['text']
            assert (pid != after) == sleep
        finally:
            child.stdin.close()
            child.wait(timeout=12)


if __name__ == '__main__':
    worker()
