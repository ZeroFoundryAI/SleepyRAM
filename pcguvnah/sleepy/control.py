"""PCGuvnah's side of the SleepyRAM contract (see README.md).

status()          what every running gateway reports
request_nap()     ask idle servers to stop now (memory pressure)
set_wake_policy() CPU priority for servers as they start (focus, game, pinned task)
"""
import os
import time

from .gateway import PRIORITIES, STALE, atomic_write_json, read_json, state_dir

try:
    import psutil
except Exception:  # pragma: no cover
    psutil = None


def _alive(pid):
    if not isinstance(pid, int):
        return False
    if psutil is not None:
        return psutil.pid_exists(pid)
    return True


def status(now=None):
    now = now or time.time()
    gateways = []
    folder = state_dir() / 'gateways'
    try:
        files = list(folder.glob('*.json'))
    except OSError:
        files = []
    for f in files:
        rec = read_json(f)
        if not rec or not isinstance(rec.get('updated_at'), (int, float)):
            continue
        if rec['updated_at'] > now + 5:  # dated in the future: not a real heartbeat
            continue
        if now - rec['updated_at'] > STALE or not _alive(rec.get('gateway_pid')):
            if now - rec['updated_at'] > STALE * 6:
                try:
                    f.unlink()  # a gateway that died without cleaning up
                except OSError:
                    pass
            continue
        gateways.append(rec)
    gateways.sort(key=lambda r: (r.get('client', ''), r.get('server', '')))
    awake = [g for g in gateways if g.get('state') in ('awake', 'busy')]
    return {
        'gateways': gateways,
        'awake': len(awake),
        'asleep': len(gateways) - len(awake),
        'rss_bytes_awake': sum(int(g.get('rss_bytes') or 0) for g in awake),
        'policy': current_policy(),
    }


MIN_NAP_IDLE = 60  # a server used in the last minute is never napped: a reply may be on its way


def request_nap(reason, min_idle_seconds=60):
    """Ask every gateway to stop its server if it has been idle at least min_idle_seconds.

    Busy servers, servers with live resource subscriptions and servers marked
    stateful (browsers) are never napped. The floor is MIN_NAP_IDLE seconds.
    """
    if not isinstance(min_idle_seconds, (int, float)) or min_idle_seconds != min_idle_seconds \
            or min_idle_seconds < 0:
        raise ValueError('min_idle_seconds must be a number >= 0')
    record = {'requested_at': time.time(), 'reason': str(reason)[:200],
              'min_idle_seconds': int(min(max(min_idle_seconds, MIN_NAP_IDLE), 86400)), 'by_pid': os.getpid()}
    atomic_write_json(state_dir() / 'nap.json', record)
    return record


def set_wake_policy(priority, reason, owner_pid=None):
    """Set the CPU priority servers get as they wake.

    owner_pid: the process that holds this policy (PCGuvnah auto passes its own
    pid). Gateways go back to normal if that process exits, so a crashed
    controller never leaves servers throttled. Leave it out for a setting the
    user chose, which stays until changed.
    """
    if priority not in PRIORITIES:
        raise ValueError('priority must be one of ' + ', '.join(PRIORITIES))
    if owner_pid is not None and (not isinstance(owner_pid, int) or owner_pid <= 0):
        raise ValueError('owner_pid must be a process id')
    record = {'priority': priority, 'reason': str(reason)[:200], 'set_at': time.time(), 'by_pid': os.getpid(),
              'owner_pid': owner_pid}
    atomic_write_json(state_dir() / 'policy.json', record)
    return record


def current_policy():
    rec = read_json(state_dir() / 'policy.json') or {}
    if rec.get('owner_pid') is not None and not _alive(rec.get('owner_pid')):
        return 'normal'
    return rec.get('priority') if rec.get('priority') in PRIORITIES else 'normal'
