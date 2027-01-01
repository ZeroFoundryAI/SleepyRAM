"""python -m sleepyram <command>   (also: python -m pcguvnah sleepy <command>)

  agents                 every supported AI agent and where its config lives
  scan    [--json]       agents found on this machine and their local tool servers
  plan                   what apply would change (writes nothing)
  refresh                start each server once and save its tool catalog
  apply   --yes          wrap local servers so they start on first use
  restore --yes          put the original launch commands back
  show NAME              the wrapped command, for agents configured by hand
  status  [--json]       servers awake and asleep right now
  nap     [--min-idle S] ask idle servers to stop now
  policy  LEVEL          CPU priority for servers as they wake (normal, below_normal, idle)
  measure                memory used by tool servers, saved for before/after

Filters: --agent ID (repeatable), --server NAME (repeatable).
"""
import argparse
import copy
import filecmp
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from . import clients as C
from . import config_io as io
from .control import request_nap, set_wake_policy, status
from .gateway import (PRIORITIES, UnsafeState, atomic_write_json, catalog_key, catalog_path, private_dir,
                      read_json, state_dir)

GATEWAY_SRC = Path(__file__).with_name('gateway.py')
MARK = '--sleepy-ram'
LEGACY = ('lazy_mcp.py', 'on-demand-tools')
SLOW = ('playwright', 'browser', 'computer', 'chrome', 'puppeteer', 'selenium')


# ---------------------------------------------------------------- helpers

def gateway_python():
    exe = Path(sys.executable)
    if exe.name.lower() == 'pythonw.exe':
        exe = exe.with_name('python.exe')
    return exe.as_posix()


def installed_gateway():
    """Copy the gateway to a fixed per-user place so moving the repo never breaks configs."""
    target = private_dir(state_dir() / 'bin') / 'sleepy_gateway.py'
    if not target.exists() or not filecmp.cmp(GATEWAY_SRC, target, shallow=False):
        shutil.copyfile(GATEWAY_SRC, target)
    return target.as_posix()


def manifest_path():
    return state_dir() / 'originals.json'


def load_manifest():
    return read_json(manifest_path()) or {}


def save_manifest(data):
    atomic_write_json(manifest_path(), data)


def untrusted(server, doc):
    """Claude Code keeps per-project servers in ~/.claude.json; only projects the user trusted count."""
    c = server.container
    if len(c) == 3 and c[0] == 'projects' and c[2] == 'mcpServers':
        proj = (doc.get('projects') or {}).get(c[1]) if isinstance(doc, dict) else None
        return not (isinstance(proj, dict) and proj.get('hasTrustDialogAccepted') is True)
    return False


def unresolved(server):
    """A launch that still names ${VAR} after expansion depends on the agent's own environment."""
    launch = server.launch or {}
    values = [launch.get('command', ''), *launch.get('args', []), *launch_env(server.agent, server.entry).values()]
    return any('${' in str(v) or str(v).startswith('$') for v in values)


def kind(server):
    st = server.state
    if st != 'stdio':
        return st
    if getattr(server, 'untrusted', False):
        return 'untrusted'
    launch = server.launch
    joined = ' '.join([launch['command'], *launch['args']])
    if MARK in launch['args']:
        return 'sleepy'
    if any(tag in joined for tag in LEGACY):
        return 'other-gateway'
    return 'direct'


def legacy_real(server):
    """The real launch inside an entry wrapped by the earlier lazy_mcp.py prototype, or None."""
    launch = server.launch
    if not launch or kind(server) != 'other-gateway':
        return None
    args = launch['args']
    if not any(a.replace('\\', '/').endswith('lazy_mcp.py') for a in args) or '--' not in args:
        return None
    real = args[args.index('--') + 1:]
    return {'command': real[0], 'args': real[1:]} if real else None


def real_launch(server, migrate=False):
    """What the gateway should run for this entry, if apply may wrap it."""
    if kind(server) == 'direct':
        return server.launch
    return legacy_real(server) if migrate else None


def default_idle(name):
    low = name.lower()
    return 900 if any(word in low for word in SLOW) else 600


def scope_of(server):
    """Same-named servers in different projects get their own catalog."""
    top = tuple(server.container) in [tuple(c) for c in server.agent.containers if '*' not in c]
    if top:
        return ''
    import hashlib
    return hashlib.sha1('/'.join(server.container).encode('utf-8'), usedforsecurity=False).hexdigest()[:10]


def cat_path(server):
    return catalog_path(server.agent.id, server.name, scope_of(server))


def wrapped_args(gw, server, launch, idle):
    scope = scope_of(server)
    return ['-E', '-B', gw, MARK, '--client', server.agent.id, '--name', server.name,
            *(['--scope', scope] if scope else []),
            *(['--stateful'] if any(w in server.name.lower() for w in SLOW) else []),
            '--idle', str(idle), '--', launch['command'], *launch['args']]


def launch_env(agent, entry):
    if not isinstance(entry, dict):
        return {}
    if agent.style == 'goose':
        env = entry.get('envs')
    elif agent.style == 'opencode':
        env = entry.get('environment')
    elif agent.style == 'zed' and isinstance(entry.get('command'), dict):
        env = entry['command'].get('env')
    else:
        env = entry.get('env')
    return {str(k): os.path.expandvars(str(v)) for k, v in (env or {}).items()} if isinstance(env, dict) else {}


def scan(agent_filter=(), server_filter=()):
    """Return [(agent, path, error_or_None, [Server...])] for agents whose config exists."""
    found, seen = [], set()
    for agent in C.load_overrides():
        if agent_filter and agent.id not in agent_filter:
            continue
        for path in agent.config_paths():
            if not path.is_file():
                continue
            real = os.path.normcase(str(path.resolve()))
            if real in seen:  # two agents reading one file: edit it once
                continue
            seen.add(real)
            try:
                doc, _ = io.load(path, agent.fmt)
            except io.ConfigError as exc:
                found.append((agent, path, str(exc), []))
                continue
            items = [s for s in C.servers(agent, path, doc)
                     if not server_filter or s.name in server_filter]
            for s in items:
                s.untrusted = untrusted(s, doc)
            found.append((agent, path, None, items))
    return found


def out(obj, as_json):
    if as_json:
        print(json.dumps(obj, indent=1, default=str))
        return True
    return False


# ---------------------------------------------------------------- commands

def cmd_agents(a):
    rows = []
    for agent in C.load_overrides():
        paths = [str(p) for p in agent.config_paths()]
        rows.append({'id': agent.id, 'name': agent.name, 'format': agent.fmt, 'manual': agent.manual,
                     'paths': paths, 'present': any(Path(p).is_file() for p in paths), 'docs': agent.docs})
    if out(rows, a.json):
        return 0
    for r in rows:
        mark = 'found ' if r['present'] else ('manual' if r['manual'] else '      ')
        print('%s  %-16s %-34s %s' % (mark, r['id'], r['name'], (r['paths'] or ['(set in the app)'])[0]))
    return 0


def cmd_scan(a):
    data = []
    for agent, path, err, items in scan(a.agent, a.server):
        data.append({'agent': agent.id, 'config': str(path), 'error': err,
                     'servers': [{'name': s.name, 'where': '/'.join(s.container), 'kind': kind(s),
                                  'catalog': cat_path(s).exists()} for s in items]})
    if out(data, a.json):
        return 0
    if not data:
        print('No supported AI agent configs found. `sleepyram agents` lists where each one is looked for.')
    for row in data:
        print('%s  %s' % (row['agent'], row['config']))
        if row['error']:
            print('    cannot read: ' + row['error'])
        for s in row['servers']:
            where = '' if s['where'] in ('mcpServers', 'servers', 'mcp_servers', 'mcp', 'extensions',
                                          'context_servers') else '  (' + s['where'] + ')'
            print('    %-22s %-14s%s%s' % (s['name'], s['kind'], ' catalog' if s['catalog'] else '', where))
    return 0


def targets(a):
    """Servers apply would wrap, grouped by config file."""
    groups = {}
    for agent, path, err, items in scan(a.agent, a.server):
        if err or agent.manual:
            continue
        for s in items:
            if real_launch(s, getattr(a, 'migrate_legacy', False)) and not unresolved(s):
                groups.setdefault((agent.id, str(path)), (agent, path, []))[2].append(s)
    return list(groups.values())


def cmd_plan(a):
    total = 0
    for agent, path, items in targets(a):
        print('%s  %s' % (agent.name, path))
        for s in items:
            ready = 'ready' if cat_path(s).exists() else 'needs refresh'
            print('    wrap %-22s idle %4ds  %s' % (s.name, a.idle or default_idle(s.name), ready))
            total += 1
    if not getattr(a, 'migrate_legacy', False):
        legacy = sum(1 for _, _, _, items in scan(a.agent, a.server) for s in items if legacy_real(s))
        if legacy:
            print('%d entr%s use the earlier prototype; add --migrate-legacy to move them too.'
                  % (legacy, 'y' if legacy == 1 else 'ies'))
    print('%d server(s) would start on demand. Nothing was changed.' % total if total else
          'Nothing to wrap: every local server is already on demand, remote, or disabled.')
    return 0


def cmd_refresh(a):
    gw = installed_gateway()
    py = gateway_python()
    ok, done = True, {}
    for agent, path, err, items in scan(a.agent, a.server):
        for s in items:
            k = kind(s)
            launch = s.launch
            if k == 'sleepy':  # unwrap to find the real command
                args = launch['args']
                real = args[args.index('--') + 1:] if '--' in args else None
                launch = {'command': real[0], 'args': real[1:]} if real else None
            elif k == 'other-gateway':
                launch = legacy_real(s)
                k = 'legacy' if launch else k
            if k not in ('direct', 'sleepy', 'legacy') or not launch:
                continue
            if unresolved(s):
                print('skip %s/%s: its launch uses variables from the agent\'s own environment' % (agent.id, s.name))
                continue
            sig = json.dumps([launch, launch_env(agent, s.entry)], sort_keys=True)
            target = cat_path(s)
            if sig in done and done[sig].exists():
                private_dir(target.parent)
                shutil.copyfile(done[sig], target)
                print('OK   %s/%s (same server as above)' % (agent.id, s.name))
                continue
            env = dict(os.environ)
            env.update(launch_env(agent, s.entry))
            cwd = s.entry.get('cwd') if isinstance(s.entry, dict) and isinstance(s.entry.get('cwd'), str) else None
            scope = scope_of(s)
            cmd = [py, '-E', '-B', gw, '--client', agent.id, '--name', s.name,
                   *(['--scope', scope] if scope else []), '--refresh', '--',
                   launch['command'], *launch['args']]
            try:
                r = subprocess.run(cmd, env=env, cwd=cwd, capture_output=True, text=True, timeout=a.timeout,
                                   creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
                good = r.returncode == 0 and target.exists()
                line = '%d tools' % len((read_json(target) or {}).get('tools') or []) if good else ''
                if not good:  # server output can hold secrets: never saved, shown only when asked
                    line = 'failed (exit %d)%s' % (r.returncode, '' if a.show_errors else
                                                   '; rerun with --show-errors to see its output')
                    if a.show_errors and r.stderr:
                        print(r.stderr.rstrip(), file=sys.stderr)
            except (subprocess.TimeoutExpired, OSError) as exc:
                good, line = False, 'did not start: %s' % type(exc).__name__
            print(('OK   ' if good else 'FAIL ') + '%s/%s  %s' % (agent.id, s.name, line))
            if good:
                done[sig] = target
            ok = ok and good
    return 0 if ok else 1


def _apply_change(doc, change):
    server = change['server']
    entry = C.find_entry(doc, server)
    if entry is None:
        raise io.ConfigError('%s disappeared from %s' % (server.name, server.path))
    new = C.style(server.agent)[2](entry, change['command'], change['args'] or [])
    if change['args'] is None:
        new = C.drop_args(server.agent, new)
    C.set_entry(doc, server, new)


def launch_sha(command, args):
    return io.sha(json.dumps([command, args], ensure_ascii=False).encode('utf-8'))


def journal_path():
    return state_dir() / 'journal.json'


def recover_journal():
    """Finish an apply that died between writing a config and saving the manifest."""
    j = read_json(journal_path())
    if not j:
        return
    try:
        current = Path(j['config']).read_bytes()
    except OSError:
        current = None
    if current is not None and io.sha(current) == j.get('after_sha'):
        manifest = load_manifest()
        manifest.update(j.get('entries') or {})
        save_manifest(manifest)
        print('recovered an interrupted apply of %s' % j['config'])
    journal_path().unlink(missing_ok=True)


def cmd_apply(a):
    plan = targets(a)
    if not a.yes:
        cmd_plan(a)
        print('Run again with --yes to make these changes. A backup of every file is kept.')
        return 0
    with io.writer_lock():
        recover_journal()
        gw = installed_gateway()
        py = gateway_python()
        failed = False
        for agent, path, items in plan:
            changes = []
            for s in items:
                if not cat_path(s).exists():
                    print('skip %s/%s: no catalog yet (run `sleepyram refresh`)' % (agent.id, s.name))
                    continue
                launch = s.launch  # what restore puts back (direct launch, or the earlier wrapper)
                args = wrapped_args(gw, s, real_launch(s, getattr(a, 'migrate_legacy', False)), a.idle or default_idle(s.name))
                changes.append({'server': s, 'name': s.name, 'command': py, 'args': args,
                                'entry': {'agent': agent.id, 'config': str(path), 'container': list(s.container),
                                          'name': s.name, 'original_sha': launch_sha(launch['command'], launch['args']),
                                          'wrapped_sha': launch_sha(py, args), 'applied_at': time.time()}})
            if not changes:
                continue
            entries = {ch['server'].key: ch['entry'] for ch in changes}

            def journal(saved, data, entries=entries, path=path):
                for e in entries.values():
                    e['backup'] = str(saved)
                atomic_write_json(journal_path(), {'config': str(path), 'after_sha': io.sha(data),
                                                   'entries': entries})
            try:
                io.write_changes(path, agent.fmt, agent.id, changes, _apply_change, pinned=True,
                                 before_replace=journal)
            except io.ConfigError as exc:
                journal_path().unlink(missing_ok=True)
                print('FAIL %s: %s' % (path, exc))
                failed = True
                continue
            manifest = load_manifest()
            manifest.update(entries)
            save_manifest(manifest)
            journal_path().unlink(missing_ok=True)
            for ch in changes:
                print('on demand  %s/%s' % (agent.id, ch['name']))
    if not failed:
        print('Done. Restart each AI agent (or reload its tool servers) to use on-demand start.')
    return 1 if failed else 0


def _original_from_backup(agent, rec, server):
    """The launch as it was before apply, read from the pinned preimage and checked against its hash."""
    b = Path(rec.get('backup') or '')
    if not b.is_file():
        raise io.ConfigError('the backup taken before apply is missing (%s)' % b)
    bdoc, braw = io.load(b, agent.fmt)
    entry = C.find_entry(bdoc, server)
    launch = C.style(agent)[1](entry) if entry is not None else None
    if not launch:
        raise io.ConfigError('the backup no longer holds %s' % server.name)
    if launch_sha(launch['command'], launch['args']) != rec.get('original_sha'):
        raise io.ConfigError('the backup of %s does not match what was applied' % server.name)
    return launch, C.args_present(agent, entry), bdoc, braw


def cmd_restore(a):
    with io.writer_lock():
        recover_journal()
        return _restore(a)


def _restore(a):
    manifest = load_manifest()
    by_file = {}
    for key, rec in manifest.items():
        if a.agent and rec['agent'] not in a.agent:
            continue
        if a.server and rec['name'] not in a.server:
            continue
        by_file.setdefault((rec['agent'], rec['config']), []).append((key, rec))
    if not by_file:
        print('Nothing to restore.')
        return 0
    if not a.yes:
        for (aid, cfg), recs in by_file.items():
            print('%s  %s: %s' % (aid, cfg, ', '.join(r['name'] for _, r in recs)))
        print('Run again with --yes to restore these.')
        return 0
    agents = {ag.id: ag for ag in C.load_overrides()}
    failed = False
    for (aid, cfg), recs in by_file.items():
        agent, path = agents.get(aid), Path(cfg)
        try:
            if agent is None:
                raise io.ConfigError('unknown agent ' + aid)
            doc, raw = io.load(path, agent.fmt)
        except (OSError, io.ConfigError) as exc:
            print('FAIL %s: %s' % (cfg, exc))
            failed = True
            continue
        changes, preimages = [], []
        for key, rec in recs:
            server = C.Server(agent, path, tuple(rec['container']), rec['name'], None)
            entry = C.find_entry(doc, server)
            if entry is None:
                print('gone %s/%s (removed from the config since; nothing to restore)' % (aid, rec['name']))
                manifest.pop(key, None)
                continue
            now = C.style(agent)[1](entry)
            if not now or launch_sha(now['command'], now['args']) != rec.get('wrapped_sha'):
                print('kept %s/%s: its launch was changed after apply, so it is left as it is' % (aid, rec['name']))
                manifest.pop(key, None)
                continue
            if agent.style == 'continue':
                server.index = C.get_holder(doc, server.container).index(entry)
            try:
                launch, had_args, bdoc, braw = _original_from_backup(agent, rec, server)
            except io.ConfigError as exc:
                print('FAIL %s/%s: %s; left on demand' % (aid, rec['name'], exc))
                failed = True
                continue
            changes.append({'server': server, 'name': rec['name'], 'command': launch['command'],
                            'args': launch['args'] if had_args else None, 'key': key})
            preimages.append((bdoc, braw))
        if not changes:
            continue
        expected = copy.deepcopy(doc)
        for ch in changes:
            _apply_change(expected, ch)
        try:
            exact = None
            if len({id(b) for b in preimages}) and all(p[1] == preimages[0][1] for p in preimages) \
                    and preimages[0][0] == expected:
                exact = preimages[0][1]
            if exact is not None:
                if path.read_bytes() != raw:
                    raise io.ConfigError('changed while restoring; nothing written')
                io.backup(path, raw, agent.id)
                io.restore_bytes(path, exact)  # byte-identical to before apply
            else:
                io.write_changes(path, agent.fmt, agent.id, changes, _apply_change)
        except io.ConfigError as exc:
            print('FAIL %s: %s' % (cfg, exc))
            failed = True
            continue
        for ch in changes:
            manifest.pop(ch['key'], None)
            print('restored  %s/%s' % (aid, ch['name']))
    save_manifest(manifest)
    used = {r.get('backup') for r in manifest.values()}
    pinned = state_dir() / 'backups' / 'pinned'
    if pinned.is_dir():  # preimages no entry points to any more go to the pruned folder
        for f in pinned.rglob('*'):
            if f.is_file() and str(f) not in used:
                dest = private_dir(state_dir() / 'backups' / 'recent' / f.parent.name) / f.name
                f.replace(dest)
    return 1 if failed else 0


def cmd_show(a):
    gw = (state_dir() / 'bin' / 'sleepy_gateway.py').as_posix()
    for agent, path, err, items in scan(a.agent, [a.name]):
        for s in items:
            if kind(s) != 'direct':
                continue
            args = wrapped_args(gw, s, s.launch, a.idle or default_idle(s.name))
            print('%s (%s)\n  command: %s\n  args:    %s' % (s.name, agent.name, gateway_python(), json.dumps(args)))
            return 0
    print('No direct local server named %s. For a hand-configured agent use:' % a.name)
    print('  command: %s' % gateway_python())
    print('  args:    ["-E", "-B", "%s", "%s", "--client", "AGENT", "--name", "%s", "--", "<real command>", "<args>"]'
          % (gw, MARK, a.name))
    return 0


def cmd_status(a):
    st = status()
    if out(st, a.json):
        return 0
    if not st['gateways']:
        print('No on-demand servers running.')
        return 0
    for g in st['gateways']:
        rss = (g.get('rss_bytes') or 0) / 2 ** 20
        print('%-14s %-22s %-7s %7.1f MB' % (g['client'], g['server'], g['state'], rss))
    print('%d awake, %d asleep, %.1f MB in awake servers, wake priority %s'
          % (st['awake'], st['asleep'], st['rss_bytes_awake'] / 2 ** 20, st['policy']))
    return 0


def cmd_nap(a):
    rec = request_nap(a.reason, a.min_idle or 60)
    print('Asked idle servers (idle %ds or more) to stop.' % rec['min_idle_seconds'])
    return 0


def cmd_policy(a):
    set_wake_policy(a.level, a.reason)
    print('Servers now wake at %s priority.' % a.level)
    return 0


def _signature(launch):
    for arg in launch['args']:
        if not arg.startswith('-'):
            return arg
    return launch['command']


def cmd_measure(a):
    try:
        import psutil
    except ImportError:
        print('measure needs psutil (pip install psutil)')
        return 1
    sigs = {}
    for agent, path, err, items in scan():
        for s in items:
            if kind(s) == 'direct':
                sigs[_signature(s.launch)] = s.name
    st = status()
    managed = set()
    for g in st['gateways']:
        if g.get('child_pid'):
            try:
                root = psutil.Process(g['child_pid'])
                managed.update(p.pid for p in [root, *root.children(recursive=True)])
            except psutil.Error:
                pass
    gw_n = gw_rss = direct_n = direct_rss = 0
    for p in psutil.process_iter(['pid', 'cmdline', 'memory_info']):
        cmdline = ' '.join(p.info.get('cmdline') or [])
        mem = p.info.get('memory_info')
        rss = mem.rss if mem else 0
        if MARK in cmdline:
            gw_n += 1
            gw_rss += rss
        elif p.info['pid'] not in managed and any(sig and sig in cmdline for sig in sigs):
            direct_n += 1
            direct_rss += rss
    report = {'at': time.strftime('%Y-%m-%dT%H:%M:%S'), 'gateways': gw_n, 'gateway_rss': gw_rss,
              'awake_servers': st['awake'], 'awake_rss': st['rss_bytes_awake'],
              'direct_processes': direct_n, 'direct_rss': direct_rss,
              'total_rss': gw_rss + st['rss_bytes_awake'] + direct_rss}
    folder = private_dir(state_dir() / 'reports')
    previous = sorted(folder.glob('*.json'))
    atomic_write_json(folder / (time.strftime('%Y%m%d-%H%M%S') + '.json'), report)
    if out(report, a.json):
        return 0
    mb = lambda b: '%.1f MB' % (b / 2 ** 20)
    print('Gateways (small, always on):  %d  %s' % (gw_n, mb(gw_rss)))
    print('Servers awake right now:      %d  %s' % (st['awake'], mb(st['rss_bytes_awake'])))
    print('Servers running directly:     %d  %s' % (direct_n, mb(direct_rss)))
    print('Total for AI tool servers:        %s' % mb(report['total_rss']))
    if previous:
        first = read_json(previous[0]) or {}
        if first.get('total_rss'):
            print('First measurement (%s): %s' % (first.get('at'), mb(first['total_rss'])))
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(prog="sleepyram", description="SleepyRAM: AI tool servers sleep until needed")
    sub = ap.add_subparsers(dest='cmd', required=True)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument('--agent', action='append', default=[])
    common.add_argument('--server', action='append', default=[])
    common.add_argument('--json', action='store_true')
    common.add_argument('--idle', type=int, default=0, help='seconds before an unused server stops')
    common.add_argument('--migrate-legacy', action='store_true',
                        help='also move entries from the earlier lazy_mcp.py prototype (restore puts them back)')
    for name in ('agents', 'scan', 'plan', 'status'):
        sub.add_parser(name, parents=[common])
    r = sub.add_parser('refresh', parents=[common])
    r.add_argument('--timeout', type=int, default=240)
    r.add_argument('--show-errors', action='store_true', help="print a failing server's output (not saved)")
    for name in ('apply', 'restore'):
        sp = sub.add_parser(name, parents=[common])
        sp.add_argument('--yes', action='store_true')
    s = sub.add_parser('show', parents=[common])
    s.add_argument('name')
    n = sub.add_parser('nap', parents=[common])
    n.add_argument('--min-idle', type=int, default=0)
    n.add_argument('--reason', default='asked from the command line')
    p = sub.add_parser('policy', parents=[common])
    p.add_argument('level', choices=PRIORITIES)
    p.add_argument('--reason', default='set from the command line')
    sub.add_parser('measure', parents=[common])
    a = ap.parse_args(argv)
    try:
        return globals()['cmd_' + a.cmd](a)
    except (io.ConfigError, UnsafeState) as exc:
        print('sleepy: %s' % exc, file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
