"""Windows black-box checks for the standalone binary. No external packages or live settings."""
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time


def fixture():
    version, caps = Path("protocol.txt").read_text().split()
    for line in sys.stdin:
        message = json.loads(line)
        if "id" not in message:
            continue
        method = message["method"]
        if method == "initialize":
            result = {"protocolVersion": version, "capabilities": {"tools": {"listChanged": caps == "yes"}},
                      "serverInfo": {"name": "fixture", "version": "1"}}
        elif method == "tools/list":
            result = {"tools": [{"name": "probe", "inputSchema": {"type": "object"}}]}
        else:
            with open("delivered.txt", "a") as log:
                log.write("delivered\n")
            result = {"content": [{"type": "text", "text": "ok"}]}
        print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)


def check(bin_path, home):
    env = {**os.environ, **{key: str(home) for key in
           "TEMP TMP USERPROFILE HOME LOCALAPPDATA APPDATA CODEX_HOME SLEEPY_RAM_HOME".split()}}
    config = dict(env=env, cwd=home, creationflags=subprocess.CREATE_NO_WINDOW)
    protocol = home / "protocol.txt"
    delivered = home / "delivered.txt"

    def cli(*args):
        return json.loads(subprocess.check_output([bin_path, *args], timeout=10, **config))

    def connection(expect_error):
        cmd = [bin_path, "--sleepy-ram", "--name", "fixture", "--idle", "1", "--",
               sys.executable, "-B", str(Path(__file__).resolve()), "--fixture"]
        p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, **config)
        responses = queue.Queue()
        def receive():
            for line in p.stdout:
                responses.put(json.loads(line))
        threading.Thread(target=receive, daemon=True).start()

        def request(number, method, params):
            msg = {"jsonrpc": "2.0", "method": method, "params": params}
            if number:
                msg["id"] = number
            p.stdin.write(json.dumps(msg).encode() + b"\n")
            p.stdin.flush()
            if number:
                reply = responses.get(timeout=10)
                assert reply["id"] == number
                return reply
        try:
            result = request(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                             "clientInfo": {"name": "test", "version": "1"}})
            assert result["result"]["protocolVersion"] == "2024-11-05"
            request(None, "notifications/initialized", {})
            assert request(2, "tools/list", {})["result"]["tools"][0]["name"] == "probe"
            reply = request(3, "tools/call", {"name": "probe", "arguments": {}})
            assert ("error" in reply) == expect_error
            if not expect_error:
                assert reply["result"]["content"][0]["text"] == "ok"
        finally:
            p.stdin.close()
            assert p.wait(timeout=10) == 0

    for count, change in enumerate(("2025-06-18 no", "2024-11-05 yes"), 1):
        protocol.write_text("2024-11-05 no")
        connection(False)
        protocol.write_text(change)
        connection(True)
        assert delivered.read_text().splitlines() == ["delivered"] * count
    print("Negotiated version retained. Changed versions and capabilities blocked before delivery.", flush=True)

    # Bound an inherited pipe failure independently of communicate() on Windows.
    errors = []
    done = threading.Event()
    def start():
        try:
            cli("auto", "local")
        except Exception as e:
            errors.append(e)
        finally:
            done.set()
    t = threading.Thread(target=start, daemon=True)
    try:
        t.start()
        assert done.wait(5) and not errors, "Launcher did not close its output"
        for _ in range(40):
            if cli("status")["health"] == "Online":
                break
            time.sleep(.15)
        else:
            raise AssertionError("Regulator failed to start")
    finally:
        cli("auto", "off")
        for _ in range(40):
            if cli("status")["health"] == "Offline":
                break
            time.sleep(.15)
        else:
            raise AssertionError("Regulator failed to stop")
        t.join(timeout=5)
    time.sleep(16)
    assert cli("status")["health"] == "Offline"
    print("Captured launcher returned, monitor online, clean stop, delayed status offline.")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2 or sys.platform != "win32":
        raise SystemExit("Use python -B scripts/check_gateway.py path-to-SleepyRAM.exe on Windows")
    if sys.argv[1] == "--fixture":
        fixture()
    else:
        with tempfile.TemporaryDirectory(prefix="SleepyRAM check ") as folder:
            check(Path(sys.argv[1]).resolve(strict=True), Path(folder))
