"""Read and rewrite agent config files without losing anything else in them.

Every write is: back up the exact bytes, compute the new document, write it
atomically, read it back, and confirm the result equals the old document with
only the intended launch changes. Any mismatch restores the backup and raises.

Files with comments (JSONC, YAML) are edited only when the edit can be made as
a text splice, so comments survive; otherwise the write is refused with a reason.
TOML (Codex) is always spliced so comments and layout survive.
"""
import contextlib
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import time

try:
    import tomllib
except ImportError:  # pragma: no cover - Python < 3.11
    tomllib = None

try:
    import yaml
except ImportError:  # pragma: no cover
    yaml = None

from .gateway import private_dir, state_dir


class ConfigError(Exception):
    pass


# ---------------------------------------------------------------- parsing

def strip_jsonc(text):
    """Remove // and /* */ comments and trailing commas outside strings."""
    out, i, n = [], 0, len(text)
    in_str = False
    while i < n:
        c = text[i]
        if in_str:
            out.append(c)
            if c == '\\' and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if c == '"':
                in_str = False
            i += 1
            continue
        if c == '"':
            in_str = True
            out.append(c)
            i += 1
        elif text.startswith('//', i):
            j = text.find('\n', i)
            i = n if j < 0 else j
        elif text.startswith('/*', i):
            j = text.find('*/', i + 2)
            i = n if j < 0 else j + 2
        else:
            out.append(c)
            i += 1
    cleaned = ''.join(out)
    return re.sub(r',(\s*[}\]])', r'\1', cleaned)


def has_comments(text, fmt):
    if fmt in ('json', 'jsonc'):
        return strip_jsonc(text) != text
    if fmt == 'yaml':
        return any(line.lstrip().startswith('#') or ' #' in line for line in text.splitlines())
    return False


def parse(text, fmt):
    if fmt in ('json', 'jsonc'):
        return json.loads(strip_jsonc(text) if fmt == 'jsonc' else text)
    if fmt == 'toml':
        if tomllib is None:
            raise ConfigError('TOML support needs Python 3.11 or newer')
        return tomllib.loads(text)
    if fmt == 'yaml':
        if yaml is None:
            raise ConfigError('YAML support needs PyYAML (pip install pyyaml)')
        return yaml.safe_load(text) or {}
    raise ConfigError('unknown format ' + fmt)


def load(path, fmt):
    raw = Path(path).read_bytes()
    text = raw.decode('utf-8-sig')
    try:
        return parse(text, fmt), raw
    except Exception as exc:
        raise ConfigError('%s: cannot parse (%s)' % (path, exc))


# ---------------------------------------------------------------- serialising

def _indent_of(text):
    m = re.search(r'\n([ \t]+)"', text)
    if not m:
        return 2
    ws = m.group(1)
    return '\t' if ws.startswith('\t') else len(ws)


def dump_json(doc, original_text):
    out = json.dumps(doc, indent=_indent_of(original_text), ensure_ascii=False)
    if '\r\n' in original_text:
        out = out.replace('\n', '\r\n')
    if original_text.endswith(('\n', '\r\n')):
        out += '\r\n' if '\r\n' in original_text else '\n'
    return out


def _toml_str(value):
    return json.dumps(value, ensure_ascii=False)  # JSON basic strings are valid TOML basic strings


def _toml_array(values):
    return '[' + ', '.join(_toml_str(v) for v in values) + ']'


def _value_end(text, start):
    """Index just past a TOML value starting at `start` (string, array or scalar)."""
    depth, i, n = 0, start, len(text)
    quote = None
    while i < n:
        c = text[i]
        if quote:
            if quote in ('"', '"""') and c == '\\':
                i += 2
                continue
            if text.startswith(quote, i):
                i += len(quote)
                quote = None
                if depth == 0:
                    return i
                continue
            i += 1
            continue
        if text.startswith('"""', i) or text.startswith("'''", i):
            quote = text[i:i + 3]
            i += 3
        elif c in '"\'':
            quote = c
            i += 1
        elif c == '[':
            depth += 1
            i += 1
        elif c == ']':
            depth -= 1
            i += 1
            if depth == 0:
                return i
        elif c == '#' and depth > 0:
            j = text.find('\n', i)
            i = n if j < 0 else j
        elif c in '\r\n' and depth == 0:
            return i
        else:
            i += 1
    return i


def _toml_header(name):
    bare = re.fullmatch(r'[A-Za-z0-9_-]+', name)
    names = [re.escape(name)] if bare else []
    names += [re.escape(_toml_str(name)), re.escape("'%s'" % name)]
    return re.compile(r'^[ \t]*\[[ \t]*mcp_servers[ \t]*\.[ \t]*(?:%s)[ \t]*\][ \t]*(?:#[^\r\n]*)?\r?$' % '|'.join(names), re.M)


def splice_toml(text, name, command, args):
    m = _toml_header(name).search(text)
    if not m:
        raise ConfigError('section [mcp_servers.%s] not found as a plain table' % name)
    start = m.end()
    nxt = re.compile(r'^[ \t]*\[', re.M).search(text, start)
    end = nxt.start() if nxt else len(text)
    section = text[start:end]
    nl = '\r\n' if '\r\n' in text else '\n'

    def replace_key(sec, key, value):
        km = re.compile(r'^([ \t]*)%s[ \t]*=[ \t]*' % re.escape(key), re.M).search(sec)
        if not km:
            return sec, False
        vend = _value_end(sec, km.end())
        return sec[:km.end()] + value + sec[vend:], True

    section, ok = replace_key(section, 'command', _toml_str(command))
    if not ok:
        raise ConfigError('[mcp_servers.%s] has no command line to replace' % name)
    if args is None:  # restore an entry that had no args line
        am = re.compile(r'^[ \t]*args[ \t]*=[ \t]*', re.M).search(section)
        if am:
            vend = _value_end(section, am.end())
            line_end = re.compile(r'[^\r\n]*(\r?\n)?').match(section, vend).end()
            section = section[:am.start()] + section[line_end:]
        return text[:start] + section + text[end:]
    section, ok = replace_key(section, 'args', _toml_array(args))
    if not ok:
        cm = re.compile(r'^[ \t]*command[ \t]*=[^\r\n]*', re.M).search(section)
        section = section[:cm.end()] + nl + 'args = ' + _toml_array(args) + section[cm.end():]
    return text[:start] + section + text[end:]


# ---------------------------------------------------------------- backups

def sha(data):
    return hashlib.sha256(data).hexdigest()


@contextlib.contextmanager
def writer_lock(timeout=600):
    """One SleepyRAM writer at a time; a lock older than `timeout` seconds is stale."""
    lock = private_dir(state_dir()) / 'write.lock'
    for _ in range(2):
        try:
            fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
            break
        except FileExistsError:
            try:
                age = time.time() - lock.stat().st_mtime
            except OSError:
                continue
            if age < timeout:
                raise ConfigError('another SleepyRAM apply or restore is running (lock %s)' % lock)
            lock.unlink(missing_ok=True)
    else:
        raise ConfigError('could not take the write lock %s' % lock)
    try:
        os.write(fd, str(os.getpid()).encode())
        os.close(fd)
        yield
    finally:
        lock.unlink(missing_ok=True)


def backup(path, raw, agent_id, pinned=False):
    """Keep the exact bytes. Pinned backups are the preimages restore depends on: never pruned."""
    folder = private_dir(state_dir() / 'backups' / ('pinned' if pinned else 'recent') / agent_id)
    stamp = time.strftime('%Y%m%d-%H%M%S')
    target = folder / ('%s-%s' % (stamp, Path(path).name))
    n = 1
    while target.exists():
        n += 1
        target = folder / ('%s-%d-%s' % (stamp, n, Path(path).name))
    target.write_bytes(raw)
    if os.name != 'nt':
        os.chmod(target, 0o600)
    keep = [] if pinned else sorted(folder.iterdir(), key=lambda p: p.stat().st_mtime)
    for old in keep[:-40]:
        try:
            old.unlink()
        except OSError:
            pass
    return target


def _atomic_bytes(path, data):
    path = Path(path)
    tmp = path.with_name('.%s.sleepy-%d.tmp' % (path.name, os.getpid()))
    tmp.write_bytes(data)
    try:
        shutil.copymode(path, tmp)
    except OSError:
        pass
    os.replace(tmp, path)


# ---------------------------------------------------------------- the one write path

def write_changes(path, fmt, agent_id, changes, apply_change, pinned=False, before_replace=None):
    """Apply launch changes to one config file safely.

    changes:        list of opaque change records
    apply_change:   fn(doc, change) mutating a parsed document (used for the
                    expected result and, for JSON/YAML, the write itself)
    pinned:         keep the preimage as a pinned backup (apply)
    before_replace: fn(backup_path, new_bytes) called just before the file is
                    replaced, so a recovery journal exists if the process dies
    returns the backup path, or None when nothing needed to change.
    """
    doc, raw = load(path, fmt)
    text = raw.decode('utf-8-sig')
    bom = raw[:3] == b'\xef\xbb\xbf'
    expected = copy.deepcopy(doc)
    for change in changes:
        apply_change(expected, change)
    if expected == doc:
        return None
    if fmt == 'toml':
        new_text = text
        for change in changes:
            new_text = splice_toml(new_text, change['name'], change['command'], change['args'])
    elif fmt in ('json', 'jsonc'):
        if has_comments(text, fmt):
            raise ConfigError('%s has comments; refusing to rewrite it. Use `sleepy show` and edit by hand.' % path)
        new_text = dump_json(expected, text)
    elif fmt == 'yaml':
        if has_comments(text, fmt):
            raise ConfigError('%s has comments; refusing to rewrite it. Use `sleepy show` and edit by hand.' % path)
        new_text = yaml.safe_dump(expected, sort_keys=False, allow_unicode=True)
    else:
        raise ConfigError('unknown format ' + fmt)
    if parse(new_text, fmt) != expected:
        raise ConfigError('%s: the edited file would not match the intended change; nothing written' % path)
    saved = backup(path, raw, agent_id, pinned)
    data = (b'\xef\xbb\xbf' if bom else b'') + new_text.encode('utf-8')
    if before_replace:
        before_replace(saved, data)
    if Path(path).read_bytes() != raw:
        raise ConfigError('%s changed while it was being edited (another program saved it); nothing written' % path)
    _atomic_bytes(path, data)
    try:
        check, _ = load(path, fmt)
    except ConfigError:
        check = None
    if check != expected:
        if Path(path).read_bytes() == data:
            _atomic_bytes(path, raw)
            raise ConfigError('%s: read-back did not match; original restored from %s' % (path, saved))
        raise ConfigError('%s was changed by another program right after the edit; left as it is. '
                          'The original is in %s' % (path, saved))
    return saved


def restore_bytes(path, raw):
    _atomic_bytes(path, raw)
