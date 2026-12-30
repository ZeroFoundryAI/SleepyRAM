"""Exercise sign-in and local CSV history in a disposable Windows profile."""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def check(exe, home):
    env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR", "COMSPEC") if k in os.environ}
    env.update({k: str(home) for k in (
        "SLEEPY_RAM_HOME", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA",
        "TEMP", "TMP", "CODEX_HOME")})
    env["PATH"] = ""
    control = home / "control"
    gateway = home / "gateways" / f"{os.getpid()}.json"
    gateway.parent.mkdir()

    def cli(*args):
        out = subprocess.run([exe, *args], env=env, cwd=home, check=True,
                             timeout=8, capture_output=True)
        return json.loads(out.stdout or "null")

    def wait_for(test, timeout=9):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            status = cli("status")
            if test(status):
                return status["live"]
            time.sleep(.25)
        raise AssertionError(status)

    def stopped():
        wait_for(lambda s: s["health"] == "Offline")

    def running(logging):
        live = wait_for(lambda s: s["health"] == "Online"
                        and s["live"].get("logging") is logging)
        assert live["version"] == version and live["mode"] == "local"
        assert not live["log_error"]
        return live["controller_pid"]

    def beat():
        gateway.write_text(json.dumps(dict(server="PrivateMarker", state="asleep",
                                           client="PrivateClient", updated_at=time.time(),
                                           gateway_pid=os.getpid())))

    def rows():
        result = []
        for path in (control / "history").glob("*.csv"):
            text = path.read_text()
            assert all(x not in text for x in ("PrivateMarker", "PrivateClient", str(home)))
            for row in csv.DictReader(text.splitlines()):
                assert len(row) == 11 and row.pop("utc").endswith("Z")
                assert all(not x or x.isdigit() for x in row.values())
                result.append(row)
        return result

    version = cli("--version")
    assert not cli("history", "status")["enabled"]
    cli("--resume-local")
    assert cli("status")["health"] == "Offline"
    resume = None
    try:
        cli("auto", "local")
        pid = running(False)
        assert not rows()
        beat()
        cli("history", "on")
        assert running(True) == pid and rows()[0]["asleep"] == "1"
        cli("--resume-local")
        assert running(True) == pid
        end = time.monotonic() + 72
        while len(rows()) < 2 and time.monotonic() < end:
            beat()
            time.sleep(1)
        recorded = rows()
        assert len(recorded) == 2 and 40 <= int(recorded[-1]["samples"]) <= 65
        assert recorded[-1]["asleep"] == "1"
        cli("history", "off")
        assert running(False) == pid
        cli("auto", "off")
        stopped()
        cli("--resume-local")
        assert cli("status")["health"] == "Offline" and rows() == recorded
        settings = control / "settings.json"
        for mode in ("codex", "off"):
            settings.write_text(json.dumps({"mode": mode}))
            cli("--resume-local")
            assert cli("status")["health"] == "Offline"
        settings.write_text(json.dumps({"mode": "local"}))
        cli("history", "on")
        resume = subprocess.Popen([exe, "--resume-local"], env=env, cwd=home)
        assert running(True) == resume.pid
        assert len(rows()) == 3
    finally:
        cli("auto", "off")
        stopped()
        if resume:
            assert resume.wait(timeout=8) == 0
    print(version, "passed defaults, opt-in, duplicate launch, minute sample, CSV privacy,",
          "stop, sign-in modes and restart.")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2 or sys.platform != "win32":
        raise SystemExit("Use python -B scripts/check_history.py path-to-SleepyRAM.exe on Windows")
    with tempfile.TemporaryDirectory(prefix="SleepyRAM history ") as folder:
        check(Path(sys.argv[1]).resolve(strict=True), Path(folder))
