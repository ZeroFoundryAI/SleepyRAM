"""A tiny stdio MCP server for gateway tests.

Writes its pid to $FAKE_PIDFILE on start and appends events to $FAKE_EVENTS.
Tools: echo, ask (asks the client for sampling and returns the answer),
slow (sleeps until cancelled), grow (adds a tool and sends list_changed).
"""
import json
import os
import subprocess
import sys
import threading
import time

EVENTS = os.environ.get('FAKE_EVENTS')
TOOLS = [{'name': 'echo', 'inputSchema': {'type': 'object'}},
         {'name': 'ask', 'inputSchema': {'type': 'object'}},
         {'name': 'slow', 'inputSchema': {'type': 'object'}},
         {'name': 'grow', 'inputSchema': {'type': 'object'}}]
lock = threading.Lock()
waiting = {}
cancelled = set()


def event(text):
    if EVENTS:
        with open(EVENTS, 'a', encoding='utf-8') as fh:
            fh.write(text + '\n')


def send(obj):
    with lock:
        sys.stdout.write(json.dumps({'jsonrpc': '2.0', **obj}) + '\n')
        sys.stdout.flush()


def protect(key, active):
    # No resource may open until the gateway confirms protection.
    rid = 'reservation-' + key
    ev = threading.Event()
    waiting[rid] = [ev, None]
    send({'id': rid, 'method': 'zerofoundry.ai/sleepyram/hold',
          'params': {'key': key, 'active': active}})
    assert ev.wait(8)
    assert waiting.pop(rid)[1] == {'active': active}


def tool(msg):
    name = msg['params']['name']
    rid = msg['id']
    if name in ('guard_open', 'guard_close', 'guard_failed', 'guard_cancel'):
        key = msg['params']['arguments']['key']
        if name != 'guard_close':
            event('requesting ' + key)
            protect(key, True)
            event('reserved ' + key)
        if name == 'guard_cancel':
            for _ in range(200):
                if rid in cancelled:
                    break
                time.sleep(0.05)
            assert rid in cancelled
            event('cleanup pending')
            for _ in range(300):
                if os.path.exists(EVENTS + '.clean'):
                    break
                time.sleep(0.05)
            assert os.path.exists(EVENTS + '.clean')
        if name != 'guard_open':
            event('cleanup complete ' + key)
            protect(key, False)
            event('released ' + key)
        else:
            event('opened ' + key)
        if name == 'guard_failed':
            send({'id': rid, 'error': {'code': -32603, 'message': 'Synthetic open failed'}})
        elif name != 'guard_cancel':
            send({'id': rid, 'result': {'content': []}})
        return
    if name == 'deferred_open':
        def after_call():
            for _ in range(200):
                if os.path.exists(EVENTS + '.go'):
                    protect('private-fixture-A', True)
                    event('background open acknowledged')
                    return
                time.sleep(0.02)
        threading.Thread(target=after_call, daemon=True).start()
        send({'id': rid, 'result': {'content': []}})
        return
    if name == 'orphan_prompt':
        send({'id': 'ask-private-fixture', 'method': 'sampling/createMessage', 'params': {'messages': [], 'maxTokens': 1}})
        send({'id': rid, 'result': {'content': []}})
        return
    if name == 'ambiguous':
        send({'method': 'notifications/zerofoundry.ai/sleepyram/hold',
              'params': {'key': 'private-fixture-key', 'active': 'invalid'}})
        send({'id': rid, 'result': {'content': []}})
        return
    if name in ('open_slow', 'close_handle'):
        send({'method': 'notifications/zerofoundry.ai/sleepyram/hold',
              'params': {'key': 'browser', 'active': name == 'open_slow'}})
        if name == 'close_handle':
            send({'id': rid, 'result': {'content': []}})
            return
        event('hold sent')
        name = 'slow'
    if name == 'echo':
        send({'id': rid, 'result': {'content': [{'type': 'text', 'text': json.dumps(msg['params'].get('arguments'))}]}})
    elif name == 'ask':
        ev = threading.Event()
        waiting['q1'] = [ev, None]
        send({'id': 'q1', 'method': 'sampling/createMessage', 'params': {'messages': [], 'maxTokens': 5}})
        ev.wait(10)
        answer = waiting.pop('q1')[1]
        send({'id': rid, 'result': {'content': [{'type': 'text', 'text': json.dumps(answer)}]}})
    elif name == 'slow':
        token = (msg['params'].get('_meta') or {}).get('progressToken')
        if token is not None:
            send({'method': 'notifications/progress', 'params': {'progressToken': token, 'progress': 1}})
        for _ in range(200):
            if rid in cancelled:
                event('cancelled %s' % rid)
                return
            time.sleep(0.05)
        send({'id': rid, 'result': {'content': []}})
    elif name == 'grow':
        TOOLS.append({'name': 'extra', 'inputSchema': {'type': 'object'}})
        send({'method': 'notifications/tools/list_changed'})
        send({'id': rid, 'result': {'content': []}})


def main():
    if os.environ.get('FAKE_PIDFILE'):
        with open(os.environ['FAKE_PIDFILE'], 'w') as fh:
            fh.write(str(os.getpid()))
    event('start')
    if os.environ.get('FAKE_GRANDCHILD'):  # like npx: the real work runs in a grandchild
        kid = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600)'])
        with open(os.environ['FAKE_GRANDCHILD'], 'w') as fh:
            fh.write(str(kid.pid))
    time.sleep(float(os.environ.get('FAKE_SLOW_START') or 0))
    for line in sys.stdin:
        msg = json.loads(line)
        method = msg.get('method')
        if method == 'initialize':
            event('init ' + json.dumps(msg['params'].get('capabilities')))
            send({'id': msg['id'], 'result': {'protocolVersion': os.environ.get('FAKE_PROTO') or
                                              msg['params']['protocolVersion'],
                                              'capabilities': {'tools': {'listChanged': True},
                                                               'resources': {'subscribe': True}},
                                              'serverInfo': {'name': 'fake', 'version': '1'}}})
        elif method == 'tools/list':
            send({'id': msg['id'], 'result': {'tools': list(TOOLS)}})
        elif method == 'server/discover':  # a modern client's first request, no initialize
            send({'id': msg['id'], 'result': {'supportedVersions': ['2026-07-28'],
                                              'capabilities': {'tools': {}}}})
        elif method == 'resources/list':  # two pages
            params = msg.get('params') or {}
            if params.get('fail'):
                send({'id': msg['id'], 'error': {'code': -32000, 'message': 'Temporary failure'}})
            elif params.get('second'):
                send({'id': msg['id'], 'result': {'resources': [], 'nextCursor': 'other'}})
            elif params.get('cursor') == 'other':
                send({'id': msg['id'], 'result': {'resources': [], 'nextCursor': 'last'}})
            elif params.get('cursor') == 'last':
                send({'id': msg['id'], 'result': {'resources': [{'uri': 'fake://last', 'name': 'last'}]}})
            elif params.get('cursor') == 'p2':
                send({'id': msg['id'], 'result': {'resources': [{'uri': 'fake://b', 'name': 'b'}]}})
            else:
                send({'id': msg['id'], 'result': {'resources': [{'uri': 'fake://a', 'name': 'a'}],
                                                  'nextCursor': 'p2'}})
        elif method in ('resources/subscribe', 'resources/unsubscribe'):
            event(method + ' ' + msg['params']['uri'])
            send({'id': msg['id'], 'result': {}})
        elif method == 'tools/call':
            threading.Thread(target=tool, args=(msg,), daemon=True).start()
        elif method == 'notifications/cancelled':
            cancelled.add(msg['params']['requestId'])
        elif method and 'id' in msg:
            send({'id': msg['id'], 'error': {'code': -32601, 'message': 'Method not found'}})
        elif 'id' in msg and 'method' not in msg and msg['id'] in waiting:
            waiting[msg['id']][1] = msg.get('result')
            waiting[msg['id']][0].set()


if __name__ == '__main__':
    main()
