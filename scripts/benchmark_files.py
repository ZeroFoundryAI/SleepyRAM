"""Run the published binary on unmodified @modelcontextprotocol/server-filesystem with read-only cargo source snapshots."""

import os, sys, hashlib, json, shutil, time, threading, queue, statistics, subprocess as sp, concurrent.futures as cf
from pathlib import Path
import psutil
import argparse, tempfile

if sys.platform != "win32" or not __debug__:
    raise SystemExit("Run on Windows with Python assertions enabled.")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe", type=Path, required=True, help="SleepyRAM.exe to run")
parser.add_argument("--compare-exe", type=Path, help="Compare this earlier managed EXE with --exe instead of direct mode")
parser.add_argument("--out", type=Path, required=True, help="New JSON result file")
parser.add_argument("--pairs", type=int, default=5, choices=range(1, 21))
parser.add_argument("--servers", type=int, default=8, choices=(8, 54))
parser.add_argument(
    "--cargo-home",
    type=Path,
    default=Path(os.getenv("CARGO_HOME", Path.home() / ".cargo")),
)
options = parser.parse_args()
count = options.servers
idle = 5 if count == 8 else 20
ticks = 20 * (idle + 5)
def check_capacity():
    if count == 54 and psutil.virtual_memory().available < 4096 * 1048576:
        raise RuntimeError("Stopping scale test to preserve desktop headroom")
target = options.out.resolve()
if target.exists():
    raise SystemExit("Choose a new result path.")
exe = options.exe.resolve(strict=True)
sha = lambda b: hashlib.sha256(b).hexdigest()
app = (
    Path(__file__).resolve().parent
    / "node_modules/@modelcontextprotocol/server-filesystem"
)
node = shutil.which("node")
if not node or not (app / "dist/index.js").exists():
    raise SystemExit("Check Node and run npm ci in scripts first.")
temp = tempfile.TemporaryDirectory(prefix="sleepyram-files-")
w = Path(temp.name)
packages = "winit-0.30.13 egui-0.31.1 image-0.25.10 serde_json-1.0.150 epaint-0.31.1 syn-2.0.117 png-0.18.1 image-webp-0.2.5".split()
roots = []
manifest = {}
for name in packages:
    src = next((options.cargo_home / "registry/src").glob("*/" + name + "/src"))
    if src.is_symlink() or any(
        f.is_symlink() or (hasattr(f, "is_junction") and f.is_junction())
        for f in src.rglob("*")
    ):
        raise ValueError("Expected ordinary source files")
    dest = w / "code" / name
    if not dest.exists():
        shutil.copytree(src, dest)
    files = sorted(
        (f for f in dest.rglob("*.rs") if 1200 < f.stat().st_size < 32000),
        key=lambda x: x.name,
    )
    assert len(files) >= 4, name
    manifest[name] = {
        f.relative_to(dest).as_posix(): sha(f.read_bytes()) for f in files
    }
    roots.append([(f, f.read_bytes().decode("utf8")) for f in files])


class Files:
    def __init__(self, i, managed, profile):
        self.i = i
        check_capacity()
        root = w / "code" / packages[i % len(packages)]
        profile.mkdir(parents=True)
        env = {
            **{
                k: os.environ[k]
                for k in ("SystemRoot", "WINDIR", "PATH", "COMSPEC")
                if k in os.environ
            },
            **{
                k: str(profile)
                for k in "LOCALAPPDATA APPDATA TMP TEMP SLEEPY_RAM_HOME HOME USERPROFILE".split()
            },
        }
        server = [
            node,
            str(app / "dist/index.js"),
            "--read-only",
            "--confine-roots",
            str(root),
        ]
        cmd = server
        kwargs = dict(creationflags=sp.CREATE_NO_WINDOW, cwd=profile, env=env)
        if managed:
            front = [
                str(exe),
                "--sleepy-ram",
                "--client",
                "files",
                "--name",
                "server" + str(i),
                "--idle",
                str(idle),
            ]
            sp.run(
                front + ["--refresh", "--"] + server,
                capture_output=True,
                check=True,
                timeout=35,
                **kwargs,
            )
            cmd = front + ["--"] + server
        self.p = sp.Popen(cmd, stdin=-1, stdout=-1, stderr=sp.DEVNULL, **kwargs)
        clients.append(self)
        self.ids = 0
        self.pending = {}
        self.lock = threading.Lock()
        threading.Thread(target=self.listen, daemon=True).start()
        self.call(
            "initialize",
            dict(
                protocolVersion="2025-11-25",
                capabilities={},
                clientInfo=dict(name="workload", version="1"),
            ),
        )
        self.send(dict(method="notifications/initialized"))
        tools = self.call("tools/list", {})["tools"]
        assert "read_text_file" in [t["name"] for t in tools], str(
            [t["name"] for t in tools]
        )

    def send(self, msg):
        self.p.stdin.write((json.dumps(dict(jsonrpc="2.0", **msg)) + "\n").encode())
        self.p.stdin.flush()

    def listen(self):
        for line in self.p.stdout:
            v = json.loads(line)
            if v.get("id") in self.pending:
                self.pending[v["id"]].put(v)

    def call(self, m, args):
        with self.lock:
            self.ids += 1
            rid = self.ids
            q = self.pending[rid] = queue.Queue()
            self.send(dict(method=m, params=args, id=rid))
        v = q.get(timeout=25)
        del self.pending[rid]
        assert "result" in v and not v["result"].get("isError"), str(v)[:350]
        return v["result"]

    def read(self, n):
        group = roots[self.i % len(roots)]
        f, actual = group[n % len(group)]
        v = self.call(
            "tools/call", dict(name="read_text_file", arguments={"path": str(f)})
        )
        text = v["content"][0]["text"]
        assert text == actual, (f.name, len(text), len(actual))
        return len(actual.encode())


def sample():
    ps = []
    for c in sorted(clients, key=lambda x: x.i):
        p = psutil.Process(c.p.pid)
        ps.extend([p, *p.children(recursive=True)])
    known.update(ps)
    return {
        "private_mib": sum(p.memory_info().private for p in ps) / 1048576,
        "servers": sum(p.name().lower() == "node.exe" for p in ps),
    }


def run(pair, managed):
    root = w / "file-runs" / str(time.time_ns())
    calls = 0
    with cf.ThreadPoolExecutor(max_workers=10 if count == 8 else 6) as pool:
        try:
            futures = [pool.submit(Files,i,managed,root / str(i)) for i in range(count)]
            cf.wait(futures)
            cc = [f.result() for f in futures]

            def batch(clist, n):
                return [
                    f.result()
                    for f in [pool.submit(c.read, n + j) for j, c in enumerate(clist)]
                ]

            batch(cc, 0)
            start = time.perf_counter()
            for k in range(16):
                check_capacity()
                batch(cc, count * k)
            elapsed = time.perf_counter() - start
            awake = sample()
            assert awake["servers"] == count
            start = time.perf_counter()
            active = []
            loaded = 0
            for k in range(ticks):
                time.sleep(max(0, start + 0.05 * k - time.perf_counter()))
                jobs = [pool.submit(cc[0].read, k * 5 + j) for j in range(5)]
                if k in (ticks-60, ticks-40, ticks-20):
                    check_capacity()
                    active.append(sample())
                loaded += sum(f.result() for f in jobs)
            seconds = time.perf_counter() - start
            assert all(a["servers"] == (1 if managed else count) for a in active), active
            start = time.perf_counter()
            batch(cc[1:], 0)
            wake = time.perf_counter() - start
            # At this point only liveness matters. Querying private bytes
            # can race an idle process exiting after its last reply.
            after = 0
            for client in clients:
                for child in psutil.Process(client.p.pid).children(recursive=True):
                    known.add(child)
                    try:
                        if child.name().lower() == "node.exe" and child.is_running():
                            after += 1
                    except psutil.NoSuchProcess:
                        continue
                if not managed:
                    after += int(client.p.poll() is None)
            # A slow parallel wake can outlast the first server's idle timer.
            # Verify the full server count for direct vs managed trials.
            if not options.compare_exe:
                assert after == count, (after, count, wake, idle)
            return dict(
                servers_after_wake=after,
                pair=pair,
                managed=managed,
                all_active=awake,
                all_active_s=elapsed,
                under_load=active,
                median_mib=statistics.median(a["private_mib"] for a in active),
                one_active_reads=ticks * 5,
                bytes_read=loaded,
                active_s=seconds,
                remaining_wake_s=wake,
                verified=count * 17 + ticks * 5 + count - 1,
            )
        finally:
            for c in clients:
                c.p.stdin.close()
            for c in clients:
                c.p.wait(12)
            # Once a console closes Windows can deny a new wait handle.
            # Poll the recorded process identities, including creation times,
            # so neither a lingering child nor a recycled PID is overlooked.
            deadline = time.monotonic() + 4
            while True:
                remaining = [p for p in known if p.is_running()]
                if not remaining:
                    break
                assert time.monotonic() < deadline, [p.pid for p in remaining]
                time.sleep(0.05)


record = dict(
    instances=count, idle_seconds=idle, max_concurrency=10 if count==8 else 6,
    sha256=sha(exe.read_bytes()),
    filesystem=json.loads((app / "package.json").read_bytes())["version"],
    node=sp.check_output([node, "--version"], text=True).strip(),
    packages=packages,
    corpus=sha(json.dumps(manifest, sort_keys=True).encode()),
    source_files=sum(map(len, roots)),
    rows=[],
)
candidate = exe
if options.compare_exe:
    baseline = options.compare_exe.resolve(strict=True)
    record["baseline_sha256"] = sha(baseline.read_bytes())

for i in range(1, options.pairs + 1):
    for use_candidate in [False, True] if i % 2 else [True, False]:
        clients = []
        known = set()
        if options.compare_exe:
            exe = candidate if use_candidate else baseline
        managed = use_candidate or options.compare_exe is not None
        row = run(i, managed)
        if count == 8:
            row["seven_wake_s"] = row["remaining_wake_s"]
            row["all_active_128_s"] = row["all_active_s"]
        if options.compare_exe:
            row["build"] = "candidate" if use_candidate else "baseline"
        record["rows"].append(row)
        with target.open(
            "x" if len(record["rows"]) == 1 else "w", encoding="utf8"
        ) as out:
            json.dump(record, out, indent=2)
        print(
            i,
            row.get("build", managed),
            row["all_active"],
            row["median_mib"],
            row["remaining_wake_s"],
            flush=True,
        )
