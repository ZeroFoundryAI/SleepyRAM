"""Every agent style: apply wraps only local stdio servers, restore is byte-identical."""
import json
from pathlib import Path

import pytest

from pcguvnah.sleepy import cli, clients as C, config_io as io
from pcguvnah.sleepy.gateway import catalog_path

STD = {
    "mcpServers": {
        "files": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "./shared-folder",
                                             "--token=sentinel-arg-secret"],
                  "env": {"SERVICE_SETTING": "secret-value"}},
        "web": {"type": "http", "url": "https://example.com/mcp"},
        "off": {"command": "uvx", "args": ["thing"], "disabled": True},
    },
    "other": {"keep": [1, 2, 3]},
}

CASES = {
    'standard': ('json', json.dumps(STD, indent=2) + '\n', (('mcpServers',),)),
    'claude-projects': ('json', json.dumps({
        "mcpServers": {"files": STD["mcpServers"]["files"]},
        "projects": {"proj-one": {"hasTrustDialogAccepted": True,
                                  "mcpServers": {"files": {"command": "node", "args": ["a.js"]}}},
                     "proj-two": {"hasTrustDialogAccepted": True,
                                  "mcpServers": {"files": {"command": "node", "args": ["b.js"]}}}},
    }, indent=2), (('mcpServers',), ('projects', '*', 'mcpServers'))),
    'vscode': ('jsonc', json.dumps({"servers": {"files": {"type": "stdio", "command": "npx", "args": ["-y", "pkg"]},
                                                 "web": {"type": "http", "url": "https://e"}},
                                     "inputs": []}, indent='\t'), (('servers',),)),
    'codex': ('toml', '''# my codex config
model = "gpt-6.3-astra"

[mcp_servers.files]
command = "npx"   # launcher
args = [
  "-y",
  "@modelcontextprotocol/server-filesystem", # pinned
]
startup_timeout_sec = 30

[mcp_servers.files.env]
SERVICE_SETTING = "secret-value"

[mcp_servers."web-api"]
url = "https://example.com/mcp"

[mcp_servers.noargs]
command = "my-server"
''', (('mcp_servers',),)),
    'zed': ('jsonc', json.dumps({"context_servers": {
        "old": {"command": {"path": "node", "args": ["srv.js"], "env": {}}},
        "new": {"source": "custom", "command": "uvx", "args": ["x"]},
        "remote": {"url": "https://e"}}, "theme": "One"}, indent=2), (('context_servers',),)),
    'opencode': ('jsonc', json.dumps({"mcp": {"files": {"type": "local", "command": ["npx", "-y", "pkg"],
                                                        "enabled": True},
                                              "web": {"type": "remote", "url": "https://e"}}}, indent=2),
                 (('mcp',),)),
    'goose': ('yaml', '''extensions:
  developer:
    type: builtin
    enabled: true
  files:
    type: stdio
    cmd: npx
    args: ["-y", "pkg"]
    envs: {}
    enabled: true
    timeout: 300
''', (('extensions',),)),
    'continue': ('yaml', '''name: My config
version: 0.0.1
mcpServers:
  - name: files
    command: npx
    args: ["-y", "pkg"]
  - name: other
    command: uvx
    args: [thing]
''', (('mcpServers',),)),
}
STYLE = {'standard': 'standard', 'claude-projects': 'standard', 'vscode': 'vscode', 'codex': 'codex',
         'zed': 'zed', 'opencode': 'opencode', 'goose': 'goose', 'continue': 'continue'}
EXT = {'json': '.json', 'jsonc': '.json', 'toml': '.toml', 'yaml': '.yaml'}


@pytest.fixture
def home(tmp_path, monkeypatch):
    monkeypatch.setenv('SLEEPY_RAM_HOME', str(tmp_path / 'state'))
    return tmp_path


def make(home, monkeypatch, case, text=None, crlf=False, bom=False):
    fmt, default, containers = CASES[case]
    body = text if text is not None else default
    if crlf:
        body = body.replace('\n', '\r\n')
    path = home / ('cfg-' + case + EXT[fmt])
    path.write_bytes((b'\xef\xbb\xbf' if bom else b'') + body.encode('utf-8'))
    agent = C.Agent('t-' + case, case, fmt, STYLE[case], {'all': [str(path)]}, containers=containers)
    monkeypatch.setattr(C, 'load_overrides', lambda path=None: [agent])
    return agent, path


class Args:
    def __init__(self, **kw):
        self.agent, self.server, self.json, self.idle, self.yes = [], [], False, 0, True
        self.migrate_legacy = False
        self.__dict__.update(kw)


def fake_catalogs(agent, path):
    doc, _ = io.load(path, agent.fmt)
    for s in C.servers(agent, path, doc):
        p = cli.cat_path(s)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text('{"tools": []}')


@pytest.mark.parametrize('case', sorted(CASES))
@pytest.mark.parametrize('variant', ['plain', 'crlf-bom'])
def test_apply_then_restore_is_byte_identical(home, monkeypatch, case, variant):
    agent, path = make(home, monkeypatch, case, crlf=variant != 'plain', bom=variant != 'plain')
    before = path.read_bytes()
    doc0, _ = io.load(path, agent.fmt)
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 0
    doc1, _ = io.load(path, agent.fmt)
    wrapped = [s for s in C.servers(agent, path, doc1) if cli.kind(s) == 'sleepy']
    direct_before = [s for s in C.servers(agent, path, doc0) if cli.kind(s) == 'direct']
    assert len(wrapped) == len(direct_before) > 0
    for s in wrapped:  # the real command survives after --
        args = s.launch['args']
        assert args[0] == '-E' and '--' in args
    # nothing but launches changed: remote/disabled entries and other keys are identical
    for s0 in C.servers(agent, path, doc0):
        if cli.kind(s0) != 'direct':
            assert C.find_entry(doc1, s0) == s0.entry
    if agent.fmt == 'toml':
        text = path.read_text(encoding='utf-8-sig')
        assert '# my codex config' in text and 'SERVICE_SETTING = "secret-value"' in text
    # secrets never leave the config
    state = home / 'state'
    for f in state.rglob('*.json'):  # backups are exact private copies and are allowed to hold them
        if 'backups' not in f.parts:
            assert 'secret-value' not in f.read_text(encoding='utf-8')
    assert cli.cmd_restore(Args()) == 0
    assert path.read_bytes() == before


def test_same_name_in_two_projects_gets_two_catalogs(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'claude-projects')
    doc, _ = io.load(path, agent.fmt)
    paths = {str(cli.cat_path(s)) for s in C.servers(agent, path, doc)}
    assert len(paths) == 3


def test_jsonc_with_comments_is_refused_not_mangled(home, monkeypatch):
    text = '{\n  // my servers\n  "servers": {"a": {"type": "stdio", "command": "x", "args": []}}\n}\n'
    agent, path = make(home, monkeypatch, 'vscode', text=text)
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 1
    assert path.read_text() == text


def test_apply_without_yes_writes_nothing(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    before = path.read_bytes()
    assert cli.cmd_apply(Args(yes=False)) == 0
    assert path.read_bytes() == before


def test_apply_skips_without_catalog_and_is_idempotent(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    before = path.read_bytes()
    assert cli.cmd_apply(Args()) == 0
    assert path.read_bytes() == before  # no catalog: skipped
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    once = path.read_bytes()
    cli.cmd_apply(Args())
    assert path.read_bytes() == once  # already wrapped: untouched


def test_restore_after_user_edit_keeps_their_edit(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    doc = json.loads(path.read_text())
    doc['other']['added'] = True
    path.write_text(json.dumps(doc, indent=2))
    assert cli.cmd_restore(Args()) == 0
    doc = json.loads(path.read_text())
    assert doc['other']['added'] is True
    assert doc['mcpServers']['files']['command'] == 'npx'


def test_toml_splice_rejects_dotted_keys(home, monkeypatch):
    text = 'mcp_servers.files.command = "npx"\nmcp_servers.files.args = ["a"]\n'
    agent, path = make(home, monkeypatch, 'codex', text=text)
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 1
    assert path.read_text() == text


def test_every_agent_has_a_known_style_and_paths():
    for agent in C.AGENTS:
        assert agent.style in C.STYLES
        if not agent.manual:
            assert agent.config_paths(), agent.id


def test_manifest_holds_no_commands_or_tokens(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 0
    text = cli.manifest_path().read_text(encoding='utf-8')
    assert 'sentinel-arg-secret' not in text and 'secret-value' not in text and 'npx' not in text
    assert cli.cmd_restore(Args()) == 0


def test_crash_between_config_and_manifest_is_recovered(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    before = path.read_bytes()
    fake_catalogs(agent, path)
    real = cli.save_manifest

    def boom(data):
        raise SystemExit('power cut')
    monkeypatch.setattr(cli, 'save_manifest', boom)
    with pytest.raises(SystemExit):
        cli.cmd_apply(Args())
    (home / 'state' / 'write.lock').unlink(missing_ok=True)  # the dead process held it
    assert path.read_bytes() != before and cli.journal_path().exists()
    monkeypatch.setattr(cli, 'save_manifest', real)
    assert cli.cmd_restore(Args()) == 0
    assert path.read_bytes() == before
    assert not cli.journal_path().exists()


def test_another_program_saving_mid_apply_wins(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    theirs = b'{"mcpServers": {}, "edited": "by them"}\n'
    real_backup = io.backup

    def racing_backup(*a, **k):
        saved = real_backup(*a, **k)
        path.write_bytes(theirs)
        return saved
    monkeypatch.setattr(io, 'backup', racing_backup)
    assert cli.cmd_apply(Args()) == 1
    assert path.read_bytes() == theirs
    assert cli.load_manifest() == {}


def test_two_writers_never_run_at_once(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    before = path.read_bytes()
    with io.writer_lock():
        assert cli.main(['apply', '--yes']) == 1
    assert path.read_bytes() == before
    assert cli.main(['apply', '--yes']) == 0


def test_restore_leaves_a_launch_changed_after_apply(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    doc = json.loads(path.read_text())
    doc['mcpServers']['files']['args'] = ['my', 'own', 'launch']
    path.write_text(json.dumps(doc, indent=2))
    edited = path.read_bytes()
    assert cli.cmd_restore(Args()) == 0
    assert path.read_bytes() == edited
    assert cli.load_manifest() == {}


def test_restore_fails_closed_without_its_backup(home, monkeypatch):
    agent, path = make(home, monkeypatch, 'standard')
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    applied = path.read_bytes()
    for rec in cli.load_manifest().values():
        Path(rec['backup']).unlink()
    assert cli.cmd_restore(Args()) == 1
    assert path.read_bytes() == applied
    assert cli.load_manifest()  # still recorded, so it can be fixed and retried


def test_browser_servers_are_marked_stateful(home, monkeypatch):
    text = json.dumps({"mcpServers": {"playwright": {"command": "npx", "args": ["@playwright/mcp"]},
                                      "files": {"command": "npx", "args": ["fs"]}}})
    agent, path = make(home, monkeypatch, 'standard', text=text)
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    doc = json.loads(path.read_text())
    assert '--stateful' in doc['mcpServers']['playwright']['args']
    assert '--stateful' not in doc['mcpServers']['files']['args']
    assert '900' in doc['mcpServers']['playwright']['args']


def test_evidence_file_merges_into_valid_agents():
    agents = C.load_overrides()
    assert len(agents) >= len(C.AGENTS)
    for agent in agents:
        assert agent.style in C.STYLES and agent.fmt in ('json', 'jsonc', 'toml', 'yaml')
        assert agent.manual or agent.config_paths(), agent.id
    assert len({a.id for a in agents}) == len(agents)


def test_untrusted_project_servers_are_left_alone(home, monkeypatch):
    text = json.dumps({"projects": {"cloned-repo": {"mcpServers": {"x": {"command": "node", "args": ["x.js"]}}},
                                    "mine": {"hasTrustDialogAccepted": True,
                                             "mcpServers": {"y": {"command": "node", "args": ["y.js"]}}}}})
    agent, path = make(home, monkeypatch, 'claude-projects', text=text)
    fake_catalogs(agent, path)
    cli.cmd_apply(Args())
    doc = json.loads(path.read_text())
    assert doc['projects']['cloned-repo']['mcpServers']['x']['command'] == 'node'
    assert doc['projects']['mine']['mcpServers']['y']['command'] != 'node'


def test_malformed_and_unknown_entries_are_not_launches():
    agent = C.AGENTS[0]
    std_state, std_get = C.STYLES['standard'][0], C.STYLES['standard'][1]
    assert std_state({"type": "other", "command": "x"}) == 'unknown'
    assert std_state({"command": "x", "args": "two"}) == 'unknown'
    assert std_get({"command": "x", "args": "two"}) is None
    assert std_state({"command": "x", "args": ["a", 2]}) == 'stdio'
    assert agent.id == 'claude-code'


def test_variable_launches_are_skipped(home, monkeypatch):
    text = json.dumps({"mcpServers": {"v": {"command": "node", "args": ["${PLUGIN_ROOT}/srv.js"]}}})
    agent, path = make(home, monkeypatch, 'standard', text=text)
    fake_catalogs(agent, path)
    before = path.read_bytes()
    cli.cmd_apply(Args())
    assert path.read_bytes() == before


def test_first_positional_secret_never_reaches_state(home, monkeypatch):
    text = json.dumps({"mcpServers": {"fake": {"command": "fake", "args": ["--credential", "SYNTHETIC_MARKER_042"]}}})
    agent, path = make(home, monkeypatch, 'standard', text=text)
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 0
    for f in (home / 'state').rglob('*'):
        if f.is_file() and 'backups' not in f.parts:
            assert b'SYNTHETIC_MARKER_042' not in f.read_bytes(), f


def test_catalog_keys_never_collide():
    from pcguvnah.sleepy.gateway import catalog_key
    assert catalog_key('x', 'a/b') != catalog_key('x', 'a:b')
    long = 'n' * 155
    assert catalog_key('x', long, 'one') != catalog_key('x', long, 'two')


def test_future_heartbeat_is_not_live(home):
    import os as _os
    import time as _time
    from pcguvnah.sleepy import status
    from pcguvnah.sleepy.gateway import atomic_write_json, state_dir
    atomic_write_json(state_dir() / 'gateways' / '1.json', {
        'client': 't', 'server': 's', 'gateway_pid': _os.getpid(), 'state': 'awake',
        'updated_at': _time.time() + 500})
    assert status()['gateways'] == []


def test_legacy_prototype_entries_migrate_and_restore(home, monkeypatch):
    text = json.dumps({"mcpServers": {"old": {"command": "python.exe", "args": [
        "-I", "-B", "on-demand-tools/lazy_mcp.py", "--name", "old", "--idle", "600", "--", "node", "srv.js"]}}},
        indent=2)
    agent, path = make(home, monkeypatch, 'standard', text=text)
    before = path.read_bytes()
    fake_catalogs(agent, path)
    assert cli.cmd_apply(Args()) == 0
    assert path.read_bytes() == before  # not without the flag
    assert cli.cmd_apply(Args(migrate_legacy=True)) == 0
    args = json.loads(path.read_text())['mcpServers']['old']['args']
    assert args[-3:] == ['--', 'node', 'srv.js'] and 'lazy_mcp.py' not in ' '.join(args)
    assert cli.cmd_restore(Args()) == 0
    assert path.read_bytes() == before
