"""Exercise every file adapter with a disposable config and an inert catalog."""
from dataclasses import replace
import json
from types import SimpleNamespace

import pytest

from pcguvnah.sleepy import clients, cli, config_io


def fixture(agent):
    entry = {"command": "example", "args": ["one", "two words"], "env": {"MODE": "demo"}}
    if agent.style == "goose":
        entry = {"type": "stdio", "cmd": "example", "args": entry["args"],
                 "envs": entry["env"], "enabled": True, "name": "sample"}
    elif agent.style == "opencode":
        entry = {"type": "local", "command": ["example", *entry["args"]],
                 "environment": entry["env"]}
    elif agent.style == "vscode" or agent.id == "cursor":
        entry["type"] = "stdio"
    elif agent.id == "copilot-cli":
        entry["type"] = "local"
    elif agent.style == "continue":
        entry["name"] = "sample"
    key, = agent.containers[0]
    if agent.fmt == "toml":
        return (f'[{key}.sample]\r\ncommand = "example"\r\n'
                'args = ["one", "two words"]\r\n'
                f'[{key}.sample.env]\r\nMODE = "demo"\r\n').encode()
    doc = {key: [entry] if agent.style == "continue" else {"sample": entry}}
    if agent.fmt == "yaml":
        import yaml
        return yaml.safe_dump(doc, sort_keys=False).encode()
    return json.dumps(doc, indent=2).encode()


@pytest.mark.parametrize("agent", [a for a in clients.load_overrides() if not a.manual],
                         ids=lambda agent: agent.id)
def test_registry_file_round_trip(tmp_path, monkeypatch, agent):
    """No discovery of live files and no refresh or execution of the named command."""
    monkeypatch.setenv("SLEEPY_RAM_HOME", str(tmp_path / "state"))
    path = tmp_path / ("profile." + agent.fmt)
    isolated = replace(agent, paths={"all": [str(path)]})
    monkeypatch.setattr(clients, "load_overrides", lambda: [isolated])
    raw = fixture(isolated)
    path.write_bytes(raw)
    args = SimpleNamespace(agent=[agent.id], server=["sample"], yes=True, idle=0, json=False)
    def server():
        doc, _ = config_io.load(path, agent.fmt)
        item, = clients.servers(isolated, path, doc)
        return item
    item = server()
    assert cli.kind(item) == "direct"
    catalog = cli.cat_path(item)
    assert tmp_path in catalog.parents
    catalog.parent.mkdir(parents=True, exist_ok=True)
    catalog.write_text('{"tools":[]}', encoding="utf-8")
    assert cli.cmd_apply(args) == 0
    wrapped = server()
    assert cli.kind(wrapped) == "sleepy"
    assert wrapped.name == item.name
    assert wrapped.launch["args"][-3:] == ["example", "one", "two words"]
    first = path.read_bytes()
    assert cli.cmd_apply(args) == 0
    assert path.read_bytes() == first
    assert cli.cmd_restore(args) == 0
    assert path.read_bytes() == raw
