"""Offline preflight for public release files. Never echo matched data."""
import hashlib
import io
import os
from pathlib import Path
import re
import sys
import zipfile

RULES = {
    'profile path': rb'(?:[a-z]:[\\/]+(?:users|documents and settings|home)[\\/]+|/(?:home|users)/(?!build[\\/])[\w.-]+[\\/])',
    'absolute build path': rb'(?:[a-z]:[\\/][\w .-]{2,80}[\\/]|[\\/](?:appdata|onedrive)[\\/]|[\w.\\/-]{18,}\.pdb\b)',
    'private key': rb'-----BEGIN [A-Z ]*PRIVATE KEY-----',
    'access token': rb'\b(?:gh[pousr]_|github_pat_|sk-[a-z-]*|AKIA|AIza|xox[baprs]-|eyJ[\w-]{8,}\.)[\w-]{15,}|\bbearer [\w.-]{16,}',
    'credential': rb'''(?i)(?:password|client_secret|api[_-]?key|access[_-]?token)["']?\s*[:=]\s*["']?(?!sensitive-key["'])[\w./+=-]{12,}''',
    'email': rb'[\w.+-]{2,64}@[\w.-]{2,80}\.[a-z]{2,15}\b',
    'network address': rb'\b(?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b',
}
CHECKS = [(k, re.compile(v, re.I)) for k, v in RULES.items()]


def inspect(data, markers):
    blocks = [data]
    if b'\0' in data:
        # Decode actual wide strings without joining unrelated machine instructions.
        blocks.append(b'\n'.join(m.group()[::2] for m in re.finditer(rb'(?:[ -~]\x00){4,}', data)))
    for block in blocks:
        lower = block.lower()
        if any(term in lower for term in markers):
            raise ValueError('private build marker')
        for name, rule in CHECKS:
            if rule.search(block):
                raise ValueError(name)


def scan(name, data, markers, depth=0):
    inspect(name.encode(), markers)
    if depth > 4 or len(data) > 128 * 1024 * 1024:
        raise ValueError('review size or nesting')
    if name.lower().endswith(('.pdb', '.env', '.bak', '.lnk', '.dmp', '.log', '.7z', '.tar', '.gz')):
        raise ValueError('unexpected release file')
    if name.lower().endswith('.zip') or data.startswith(b'PK\x03\x04'):
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            inspect(archive.comment, markers)
            if sum(f.file_size for f in archive.infolist()) > 128 * 1024 * 1024:
                raise ValueError('archive too large')
            for f in archive.infolist():
                inspect(f.comment + f.extra, markers)
                scan(f.filename, archive.read(f), markers, depth + 1)
    else:
        inspect(data, markers)


def main(files):
    if not files:
        raise SystemExit('Supply the exact files intended for publication.')
    terms = os.environ.get('RELEASE_PRIVATE_TERMS', '').split(';')
    terms.extend(os.environ.get(k, '') for k in ('USERNAME', 'COMPUTERNAME'))
    markers = [s.strip().lower().encode() for s in terms if len(s.strip()) >= 4]
    for index, name in enumerate(files, 1):
        try:
            path = Path(name)
            data = path.read_bytes()
            if not data:
                raise ValueError('empty file')
            scan(path.name, data, markers)
        except ValueError as error:
            raise SystemExit(f'BLOCKED file {index}: {error}') from None
        except Exception:
            raise SystemExit(f'BLOCKED file {index}: incomplete inspection') from None
        print(f'Checked file {index}: {hashlib.sha256(data).hexdigest()}')


if __name__ == '__main__':
    main(sys.argv[1:])
