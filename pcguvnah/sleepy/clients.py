"""Where every AI agent keeps its MCP servers, and how a stdio entry is shaped.

Each Agent names its user-level config files per OS, the file format, the place
servers live inside the file and an entry *style* (how command, args and env
are written). Codex's evidence file docs/agents.json, built from each vendor's
own documentation, is the authority; `load_overrides()` applies it on top of the
built-in table so a corrected path never needs a code change.
"""
from dataclasses import dataclass, field, replace
import json
import os
from pathlib import Path
import sys

HOME = Path.home()


def _platform():
    if os.name == 'nt':
        return 'win'
    return 'mac' if sys.platform == 'darwin' else 'linux'


def _roots():
    plat = _platform()
    appdata = Path(os.environ.get('APPDATA') or HOME / 'AppData' / 'Roaming')
    xdg = Path(os.environ.get('XDG_CONFIG_HOME') or HOME / '.config')
    support = HOME / 'Library' / 'Application Support'
    codex_home = Path(os.environ.get('CODEX_HOME') or HOME / '.codex')
    # {appcfg}: where Electron/VS Code style apps keep user data on this OS
    appcfg = appdata if plat == 'win' else (support if plat == 'mac' else xdg)
    return {'home': HOME, 'appdata': appdata, 'xdg': xdg, 'support': support,
            'appcfg': appcfg, 'codex_home': codex_home}


def expand(template):
    roots = _roots()
    head, _, rest = template.partition('/')
    if head.startswith('{') and head.endswith('}'):
        base = roots[head[1:-1]]
    elif head == '~':
        base = HOME
    else:
        return Path(template)
    return base.joinpath(*[p for p in rest.split('/') if p])


@dataclass(frozen=True)
class Agent:
    id: str
    name: str
    fmt: str                         # json | jsonc | toml | yaml
    style: str                       # see STYLES
    paths: dict                      # {'win'|'mac'|'linux'|'all': [templates]}
    containers: tuple = (('mcpServers',),)  # key paths to the server map; '*' matches any key
    note: str = ''
    manual: bool = False             # stored in an app database or UI only: guide, don't edit
    docs: str = ''

    def config_paths(self):
        plat = _platform()
        templates = list(self.paths.get(plat, [])) + list(self.paths.get('all', []))
        return [expand(t) for t in templates]


def _code_family(folder):
    """VS Code forks keep user settings under <appcfg>/<folder>/User."""
    return {'all': ['{appcfg}/%s/User/mcp.json' % folder]}


def _ext_storage(folder, ext, file):
    return {'all': ['{appcfg}/%s/User/globalStorage/%s/settings/%s' % (folder, ext, file)]}


AGENTS = [
    Agent('claude-code', 'Claude Code', 'json', 'standard', {'all': ['~/.claude.json']},
          containers=(('mcpServers',), ('projects', '*', 'mcpServers')),
          docs='https://code.claude.com/docs/en/mcp'),
    Agent('claude-desktop', 'Claude Desktop', 'json', 'standard',
          {'all': ['{appcfg}/Claude/claude_desktop_config.json']},
          docs='https://modelcontextprotocol.io/quickstart/user'),
    Agent('codex', 'OpenAI Codex (CLI, IDE and app)', 'toml', 'codex', {'all': ['{codex_home}/config.toml']},
          containers=(('mcp_servers',),), docs='https://developers.openai.com/codex/mcp'),
    Agent('cursor', 'Cursor', 'json', 'standard', {'all': ['~/.cursor/mcp.json']},
          docs='https://docs.cursor.com/context/model-context-protocol'),
    Agent('windsurf', 'Windsurf', 'json', 'standard', {'all': ['~/.codeium/windsurf/mcp_config.json']},
          docs='https://docs.windsurf.com/windsurf/cascade/mcp'),
    Agent('vscode', 'VS Code (GitHub Copilot)', 'jsonc', 'vscode', _code_family('Code'),
          containers=(('servers',),), docs='https://code.visualstudio.com/docs/copilot/chat/mcp-servers'),
    Agent('vscode-insiders', 'VS Code Insiders', 'jsonc', 'vscode', _code_family('Code - Insiders'),
          containers=(('servers',),), docs='https://code.visualstudio.com/docs/copilot/chat/mcp-servers'),
    Agent('copilot-cli', 'GitHub Copilot CLI', 'json', 'standard', {'all': ['~/.copilot/mcp-config.json']},
          docs='https://docs.github.com/en/copilot/how-tos/use-copilot-agents/use-copilot-cli'),
    Agent('gemini-cli', 'Gemini CLI', 'json', 'standard', {'all': ['~/.gemini/settings.json']},
          docs='https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md'),
    Agent('antigravity', 'Google Antigravity', 'json', 'standard',
          {'all': ['~/.gemini/config/mcp_config.json', '~/.gemini/antigravity/mcp_config.json']},
          docs='https://antigravity.google/docs/mcp'),
    Agent('qwen-code', 'Qwen Code', 'json', 'standard', {'all': ['~/.qwen/settings.json']},
          docs='https://github.com/QwenLM/qwen-code'),
    Agent('cline', 'Cline', 'json', 'standard',
          _ext_storage('Code', 'saoudrizwan.claude-dev', 'cline_mcp_settings.json'),
          docs='https://docs.cline.bot/mcp/configuring-mcp-servers'),
    Agent('roo-code', 'Roo Code', 'json', 'standard',
          _ext_storage('Code', 'rooveterinaryinc.roo-cline', 'mcp_settings.json'),
          docs='https://docs.roocode.com/features/mcp/using-mcp-in-roo'),
    Agent('kiro', 'Kiro', 'json', 'standard', {'all': ['~/.kiro/settings/mcp.json']},
          docs='https://kiro.dev/docs/mcp/configuration/'),
    Agent('amazon-q', 'Amazon Q Developer CLI', 'json', 'standard', {'all': ['~/.aws/amazonq/mcp.json']},
          docs='https://docs.aws.amazon.com/amazonq/latest/qdeveloper-ug/command-line-mcp-configuration.html'),
    Agent('lm-studio', 'LM Studio', 'json', 'standard', {'all': ['~/.lmstudio/mcp.json']},
          docs='https://lmstudio.ai/docs/app/plugins/mcp'),
    Agent('zed', 'Zed', 'jsonc', 'zed', {'win': ['{appdata}/Zed/settings.json'],
                                          'mac': ['~/.config/zed/settings.json'],
                                          'linux': ['{xdg}/zed/settings.json']},
          containers=(('context_servers',),), docs='https://zed.dev/docs/ai/mcp'),
    Agent('opencode', 'OpenCode', 'jsonc', 'opencode', {'all': ['{xdg}/opencode/opencode.json',
                                                                  '{xdg}/opencode/opencode.jsonc']},
          containers=(('mcp',),), docs='https://opencode.ai/docs/mcp-servers/'),
    Agent('crush', 'Crush', 'json', 'crush', {'all': ['{xdg}/crush/crush.json']},
          containers=(('mcp',),), docs='https://github.com/charmbracelet/crush'),
    Agent('goose', 'Goose', 'yaml', 'goose', {'win': ['{appdata}/Block/goose/config/config.yaml'],
                                               'mac': ['~/.config/goose/config.yaml'],
                                               'linux': ['{xdg}/goose/config.yaml']},
          containers=(('extensions',),), docs='https://block.github.io/goose/docs/getting-started/using-extensions'),
    Agent('continue', 'Continue', 'yaml', 'continue', {'all': ['~/.continue/config.yaml']},
          containers=(('mcpServers',),), docs='https://docs.continue.dev/customize/deep-dives/mcp'),
    Agent('junie', 'JetBrains Junie', 'json', 'standard', {'all': ['~/.junie/mcp/mcp.json']},
          docs='https://www.jetbrains.com/help/junie/model-context-protocol-mcp.html'),
    Agent('auggie', 'Augment (Auggie CLI)', 'json', 'standard', {'all': ['~/.augment/settings.json']},
          docs='https://docs.augmentcode.com/cli/integrations'),
    Agent('warp', 'Warp', 'json', 'standard', {'all': ['~/.warp/.mcp.json']},
          note="Servers added in Warp's settings UI live in its own database; those need `sleepy show`.",
          docs='https://docs.warp.dev/knowledge-and-collaboration/mcp'),
    Agent('jetbrains', 'JetBrains AI Assistant', 'json', 'standard', {},
          manual=True, note='Configured in the IDE settings UI; paste the wrapped command shown by `sleepy show`.',
          docs='https://www.jetbrains.com/help/ai-assistant/mcp.html'),
]

REMOTE_TYPES = {'http', 'sse', 'streamable-http', 'streamablehttp', 'streamable_http', 'remote', 'ws', 'websocket'}


# ---------------------------------------------------------------- entry styles
# get(entry) -> {'command': str, 'args': [...]} for a local stdio server, else None
# put(entry, command, args) -> a new entry with only the launch changed
# state(entry) -> 'stdio' | 'remote' | 'disabled' | 'unknown'

LOCAL_TYPES = {'', 'stdio', 'local'}


def _args_ok(args):
    """args must be absent or a list of plain values; a bare string is malformed, never split."""
    return args is None or (isinstance(args, list) and all(isinstance(a, (str, int, float)) and
                                                           not isinstance(a, bool) for a in args))


def _std_state(e):
    if not isinstance(e, dict):
        return 'unknown'
    kind = str(e.get('type') or '').lower()
    if kind in REMOTE_TYPES or any(k in e for k in ('url', 'serverUrl', 'httpUrl')):
        return 'remote'
    if e.get('disabled') is True or e.get('enabled') is False:
        return 'disabled'
    if kind not in LOCAL_TYPES or not _args_ok(e.get('args')):
        return 'unknown'
    return 'stdio' if isinstance(e.get('command'), str) and e['command'].strip() else 'unknown'


def _std_get(e):
    if _std_state(e) != 'stdio':
        return None
    return {'command': e['command'], 'args': [str(a) for a in e.get('args') or []]}


def _std_put(e, command, args):
    new = dict(e)
    new['command'] = command
    new['args'] = list(args)
    return new


def _zed_state(e):
    if not isinstance(e, dict):
        return 'unknown'
    if 'url' in e:
        return 'remote'
    if e.get('enabled') is False:
        return 'disabled'
    cmd = e.get('command')
    if isinstance(cmd, dict) and isinstance(cmd.get('path'), str):
        return 'stdio' if _args_ok(cmd.get('args')) else 'unknown'
    return 'stdio' if isinstance(cmd, str) and _args_ok(e.get('args')) else 'unknown'


def _zed_get(e):
    if _zed_state(e) != 'stdio':
        return None
    cmd = e['command']
    if isinstance(cmd, dict):
        return {'command': cmd['path'], 'args': [str(a) for a in cmd.get('args') or []]}
    return {'command': cmd, 'args': [str(a) for a in e.get('args') or []]}


def _zed_put(e, command, args):
    new = dict(e)
    if isinstance(e.get('command'), dict):
        new['command'] = dict(e['command'], path=command, args=list(args))
    else:
        new['command'], new['args'] = command, list(args)
    return new


def _oc_state(e):
    if not isinstance(e, dict):
        return 'unknown'
    if e.get('type') == 'remote' or 'url' in e:
        return 'remote'
    if e.get('enabled') is False or e.get('disabled') is True:
        return 'disabled'
    cmd = e.get('command')
    return 'stdio' if isinstance(cmd, list) and cmd and all(isinstance(c, str) for c in cmd) else 'unknown'


def _oc_get(e):
    if _oc_state(e) != 'stdio':
        return None
    return {'command': e['command'][0], 'args': list(e['command'][1:])}


def _oc_put(e, command, args):
    return dict(e, command=[command, *args])


def _goose_state(e):
    if not isinstance(e, dict):
        return 'unknown'
    kind = str(e.get('type', 'stdio')).lower()
    if kind in REMOTE_TYPES or 'uri' in e or 'url' in e:
        return 'remote'
    if kind != 'stdio':
        return 'unknown'  # builtin / platform extensions run inside goose
    if e.get('enabled') is False:
        return 'disabled'
    return 'stdio' if isinstance(e.get('cmd'), str) and _args_ok(e.get('args')) else 'unknown'


def _goose_get(e):
    if _goose_state(e) != 'stdio':
        return None
    return {'command': e['cmd'], 'args': [str(a) for a in e.get('args') or []]}


def _goose_put(e, command, args):
    return dict(e, cmd=command, args=list(args))


STYLES = {
    'standard': (_std_state, _std_get, _std_put),
    'vscode': (_std_state, _std_get, _std_put),
    'codex': (_std_state, _std_get, _std_put),
    'crush': (_std_state, _std_get, _std_put),
    'continue': (_std_state, _std_get, _std_put),
    'zed': (_zed_state, _zed_get, _zed_put),
    'opencode': (_oc_state, _oc_get, _oc_put),
    'goose': (_goose_state, _goose_get, _goose_put),
}


def style(agent):
    return STYLES[agent.style]


def args_present(agent, entry):
    """Whether the entry spells out an args list (so restore can leave it out again)."""
    if not isinstance(entry, dict) or agent.style == 'opencode':
        return True
    if agent.style == 'zed' and isinstance(entry.get('command'), dict):
        return 'args' in entry['command']
    return 'args' in entry


def drop_args(agent, entry):
    if agent.style == 'zed' and isinstance(entry.get('command'), dict):
        entry = dict(entry, command={k: v for k, v in entry['command'].items() if k != 'args'})
        return entry
    return {k: v for k, v in entry.items() if k != 'args'}


# ---------------------------------------------------------------- walking a document

@dataclass
class Server:
    agent: Agent
    path: Path
    container: tuple      # concrete key path to the map/list holding the entry
    name: str
    entry: object
    index: int = -1       # list position for list-shaped containers (Continue)

    @property
    def key(self):
        return '|'.join([self.agent.id, str(self.path), '/'.join(self.container), self.name])

    @property
    def state(self):
        return style(self.agent)[0](self.entry)

    @property
    def launch(self):
        return style(self.agent)[1](self.entry)


def _walk(doc, pattern, prefix=()):
    if not pattern:
        yield prefix, doc
        return
    head, rest = pattern[0], pattern[1:]
    if not isinstance(doc, dict):
        return
    keys = list(doc) if head == '*' else ([head] if head in doc else [])
    for key in keys:
        yield from _walk(doc[key], rest, prefix + (key,))


def servers(agent, path, doc):
    found = []
    for pattern in agent.containers:
        for where, holder in _walk(doc, pattern):
            if isinstance(holder, dict):
                for name, entry in holder.items():
                    found.append(Server(agent, path, where, str(name), entry))
            elif isinstance(holder, list):
                for i, entry in enumerate(holder):
                    if isinstance(entry, dict) and isinstance(entry.get('name'), str):
                        found.append(Server(agent, path, where, entry['name'], entry, i))
    return found


def get_holder(doc, container):
    node = doc
    for key in container:
        node = node[key]
    return node


def set_entry(doc, server, entry):
    holder = get_holder(doc, server.container)
    if isinstance(holder, list):
        holder[server.index] = entry
    else:
        holder[server.name] = entry


def find_entry(doc, server):
    try:
        holder = get_holder(doc, server.container)
    except (KeyError, TypeError):
        return None
    if isinstance(holder, list):
        for entry in holder:
            if isinstance(entry, dict) and entry.get('name') == server.name:
                return entry
        return None
    return holder.get(server.name)


# ---------------------------------------------------------------- evidence overrides

def load_overrides(path=None):
    """Apply docs/agents.json (Codex's official-source evidence) on top of AGENTS."""
    path = Path(path) if path else Path(__file__).resolve().parents[2] / 'docs' / 'agents.json'
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
    except (OSError, ValueError):
        return list(AGENTS)
    rows = data.get('agents', data) if isinstance(data, dict) else data
    by_id = {a.id: a for a in AGENTS}
    order = [a.id for a in AGENTS]
    for row in rows if isinstance(rows, list) else []:
        aid = row.get('id') if isinstance(row, dict) else None
        if not isinstance(aid, str) or not isinstance(row.get('sleepy'), dict):
            continue
        fix = row['sleepy']
        if aid not in by_id:  # a new agent registered by the evidence file needs a complete spec
            if fix.get('fmt') in ('json', 'jsonc', 'toml', 'yaml') and fix.get('style') in STYLES \
                    and isinstance(fix.get('paths'), dict):
                by_id[aid] = Agent(aid, str(row.get('name') or aid), fix['fmt'], fix['style'], {},
                                   docs=str(row.get('docs') or ''))
                order.append(aid)
            else:
                continue
        kwargs = {}
        if isinstance(fix.get('manual'), bool):
            kwargs['manual'] = fix['manual']
        if isinstance(fix.get('note'), str):
            kwargs['note'] = fix['note']
        if isinstance(fix.get('paths'), dict):
            kwargs['paths'] = fix['paths']
        if fix.get('fmt') in ('json', 'jsonc', 'toml', 'yaml'):
            kwargs['fmt'] = fix['fmt']
        if fix.get('style') in STYLES:
            kwargs['style'] = fix['style']
        if isinstance(fix.get('containers'), list):
            kwargs['containers'] = tuple(tuple(c) for c in fix['containers'])
        if kwargs:
            by_id[aid] = replace(by_id[aid], **kwargs)
    return [by_id[i] for i in order]
