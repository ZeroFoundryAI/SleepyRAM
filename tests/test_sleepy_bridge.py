"""Controller and widget tests. Never write to a user's gateway directory."""
import json
import os
from pathlib import Path
from unittest.mock import Mock, call

import pytest

from pcguvnah import auto, sleepy, widget


@pytest.fixture
def api(monkeypatch):
    gateway = Mock()
    monkeypatch.setattr(sleepy, "set_wake_policy", gateway.policy)
    monkeypatch.setattr(sleepy, "request_nap", gateway.nap)
    monkeypatch.setattr(sleepy, "status", gateway.status)
    return gateway


@pytest.mark.parametrize("game,floor", [(False, 2048), (True, 4096)])
def test_pressure_edges_and_cooldown(api, game, floor):
    bridge = auto.SleepyBridge()
    engine = auto.Regulator(6)

    def tick(at, free):
        state = dict(cpu=25, gpu=None, free=free)
        limits, _ = engine.step("browser", state, [], "balanced", game)
        bridge.step(at, limits["protect_ram"], "browser", "balanced", game, False)

    tick(0, floor - 1)
    tick(1, floor + 512)
    tick(2, floor - 1)
    tick(3, floor + 511)
    api.nap.assert_not_called()
    tick(4, floor)
    api.nap.assert_called_once_with("RAM pressure", 60)
    for at in (5, 6, 7, 8, 9, 303):
        tick(at, floor + 512 if at == 5 else floor - 1)
    assert api.nap.call_count == 1
    tick(304, floor - 1)
    tick(999, floor - 1)
    assert api.nap.call_count == 2


@pytest.mark.parametrize("kind,mode,game,pin", [
    ("browser", "focus", False, False),
    ("browser", "balanced", True, False),
    ("development", "balanced", False, True),
    ("creative", "balanced", False, False),
])
def test_priority_edges_and_cleanup(api, kind, mode, game, pin):
    bridge = auto.SleepyBridge()
    for at in range(3):
        bridge.step(at, False, kind, mode, game, pin)
    assert api.policy.call_count == 1
    assert api.policy.call_args.args[0] == "below_normal"
    assert api.policy.call_args.kwargs == {"owner_pid": os.getpid()}
    for at in (4, 5):
        bridge.step(at, False, "browser", "balanced", False, False)
    assert api.policy.call_count == 2
    assert api.policy.call_args.args[0] == "normal"
    assert not api.policy.call_args.kwargs
    bridge.step(6, False, kind, mode, game, pin)
    bridge.close()
    assert api.policy.call_args.args[0] == "normal"


def test_off_resets_even_when_watcher_is_gone(api, monkeypatch):
    store = Mock()
    monkeypatch.setattr(auto, "store", store)
    monkeypatch.setattr(auto, "os", Mock(name="os"))
    auto.os.name = "nt"
    auto.configure("off")
    store.assert_called_once_with("regulation.json", {"mode": "off"})
    assert api.policy.call_args.args[0] == "normal"


def test_io_failures_are_bounded_and_recover(api):
    bridge = auto.SleepyBridge()
    api.nap.side_effect = [OSError(), None]
    api.policy.side_effect = [PermissionError(), None, None]
    for at in (0, 1, 2, 3, 4):
        bridge.step(at, True, "games", "focus", True, False)
    assert api.policy.call_count == api.nap.call_count == 1
    for at in (10, 12, 13, 300, 400):
        bridge.step(at, True, "games", "focus", True, False)
    assert api.policy.call_count == api.nap.call_count == 2
    bridge.close()
    assert api.policy.call_args.args[0] == "normal"


def test_widget_counts_busy_memory_and_safe_errors(api):
    api.status.return_value = dict(awake=2, asleep=3, rss_bytes_awake=5 * 2**19)
    assert widget.sleepy_summary() == "2 awake · 3 asleep · 2.5 MiB"
    api.status.return_value = dict(awake=0, asleep=0, rss_bytes_awake=0)
    assert "No" in widget.sleepy_summary()
    api.status.side_effect = [OSError("private marker"), ValueError(), TypeError()]
    for _ in range(3):
        assert widget.sleepy_summary() == "Status unavailable"


def test_widget_manual_nap_debounced_and_honest(api, monkeypatch):
    monitor = object.__new__(widget.Widget)
    monitor.draw = Mock()
    monitor.nap_until = 0
    monkeypatch.setattr(widget, "live", lambda: {})
    monkeypatch.setattr(widget, "time", Mock(monotonic=Mock(side_effect=[10, 11, 16])))
    api.nap.side_effect = [None, OSError("private marker")]
    monitor.nap_now()
    assert monitor.nap_note == "Requested"
    monitor.nap_now()
    monitor.nap_now()
    assert monitor.nap_note == "Try again"
    assert api.nap.call_args_list == [call("Widget", 60)] * 2


def test_real_contract_in_isolated_directory(tmp_path, monkeypatch):
    monkeypatch.setenv("SLEEPY_RAM_HOME", str(tmp_path))
    bridge = auto.SleepyBridge()
    for at in range(3):
        bridge.step(at, True, "browser", "balanced", False, True)
    assert json.loads((tmp_path / "nap.json").read_text())["min_idle_seconds"] == 60
    policy = tmp_path / "policy.json"
    assert json.loads(policy.read_text())["priority"] == "below_normal"
    assert sleepy.status()["awake"] == 0
    bridge.close()
    assert json.loads(policy.read_text())["priority"] == "normal"


def test_widget_layout_and_nap_button(monkeypatch):
    monitor = object.__new__(widget.Widget)
    monitor.canvas = Mock()
    monitor.factor = 1
    monitor.pin = True
    monitor.more = True
    monitor.sleepy_text = "2 awake · 3 asleep · 2.5 MiB"
    monitor.nap_note = ""
    monitor.nap_now = Mock()
    monitor.text = Mock()
    monkeypatch.setattr(widget, "read", lambda *args: {})
    monitor.draw({})
    labels = [args[2] for args, _ in monitor.text.call_args_list]
    assert {"SleepyRAM", monitor.sleepy_text, "Nap now"} <= set(labels)
    for x1, y1, x2, y2, action in monitor.buttons:
        assert 0 <= x1 < x2 <= widget.WIDTH and 0 <= y1 < y2 <= widget.HEIGHT
        if action == monitor.nap_now:
            monitor.down(Mock(x=(x1 + x2) // 2, y=(y1 + y2) // 2))
    monitor.nap_now.assert_called_once_with()


def test_registry_reference_is_loadable_and_publishable():
    from pcguvnah import privacy
    from pcguvnah.sleepy import clients

    root = Path(__file__).resolve().parents[1]
    data = json.loads((root / "docs/agents.json").read_text(encoding="utf-8"))
    page = (root / "docs/agents.md").read_text(encoding="utf-8")
    rows = {row["id"]: row for row in data["agents"]}
    assert len(rows) == len(data["agents"])
    for key, row in rows.items():
        assert f'(#{key})' in page
        assert row["sources"] and all(
            url.startswith("https://") and url in page for url in row["sources"]
        )
    loaded = {a.id: a for a in clients.load_overrides(root / "docs/agents.json")}
    for aid, row in rows.items():
        agent = loaded[aid]
        assert agent.fmt == row["fmt"] and agent.paths == row["sleepy"]["paths"]
        assert agent.manual == row["manual"]
        assert [list(c) for c in agent.containers] == row["containers"]
    for name in ("docs/agents.json", "docs/agents.md", "pcguvnah/sleepy/gateway.py"):
        assert privacy.ALLOWED.fullmatch(name)
        privacy.inspect_text((root / name).read_bytes())
    for name in ("docs/other.json", "pcguvnah/sleepy/nap.json", "tests/sleepy_fixtures/user.json"):
        assert not privacy.ALLOWED.fullmatch(name)
