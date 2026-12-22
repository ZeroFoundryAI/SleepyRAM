//! Explicit, connection-local pool for trusted stateless MCP replicas.
//! No catalog cache, cross-session sharing, credential forwarding or call replay.
use super::*;
use std::{
    collections::VecDeque,
    env, fs,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
};

const CONTRACT: &str = "ai.zerofoundry.sleepyram/stateless";
const FRAME: usize = 4 * 1024 * 1024;
const LIMIT: usize = 128;
const INIT: &str = "pool:init";
const LIST: &str = "pool:list";

struct Config {
    argv: Vec<String>,
    _locks: Vec<fs::File>,
    tools: HashSet<String>,
    count: usize,
    idle: Duration,
    timeout: Duration,
    name: String,
}
fn safe_name(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
fn local_file(s: &str) -> bool {
    let p = Path::new(s);
    p.is_absolute() && s.as_bytes().get(1) == Some(&b':') && p.is_file()
}
impl Config {
    fn parse(args: &[String]) -> Result<Self> {
        let sep = args
            .iter()
            .position(|s| s == "--")
            .ok_or("Missing worker command")?;
        let argv = args[sep + 1..].to_vec();
        let mut flags = HashMap::new();
        for pair in args[..sep].chunks(2) {
            if pair.len() != 2
                || !matches!(
                    pair[0].as_str(),
                    "--workers" | "--tools" | "--name" | "--idle" | "--timeout"
                )
                || pair[1].starts_with("--")
                || flags.insert(pair[0].as_str(), pair[1].as_str()).is_some()
            {
                return Err("Invalid or duplicate pool option".into());
            }
        }
        let get = |k, default| flags.get(k).copied().unwrap_or(default);
        let count = get("--workers", "")
            .parse()
            .map_err(|_| "Specify --workers 1 to 8")?;
        let idle = get("--idle", "600")
            .parse()
            .map_err(|_| "Invalid idle interval")?;
        let timeout = get("--timeout", "120")
            .parse()
            .map_err(|_| "Invalid request deadline")?;
        let name = get("--name", "pool");
        let mut tools = HashSet::new();
        for s in get("--tools", "").split(',') {
            if !safe_name(s) || !tools.insert(s.to_owned()) || tools.len() > 64 {
                return Err("Supply distinct stateless tool names with --tools".into());
            }
        }
        if !(1..=8).contains(&count)
            || !(1..=86400).contains(&idle)
            || !(1..=3600).contains(&timeout)
            || !safe_name(name)
        {
            return Err("Invalid pool size, timeout, idle interval or name".into());
        }
        if argv.is_empty()
            || !local_file(&argv[0])
            || !argv[0].to_ascii_lowercase().ends_with(".exe")
        {
            return Err("Pool requires an absolute local executable".into());
        }
        // Keep the configured executable and explicit file arguments open without
        // delete/write sharing so a normal upgrade cannot silently mix versions.
        let mut locks = Vec::new();
        for (index, arg) in argv.iter().enumerate() {
            if index == 0 || Path::new(arg).is_absolute() {
                if !local_file(arg) {
                    return Err("Expected an absolute local file".into());
                }
                locks.push(
                    fs::OpenOptions::new()
                        .read(true)
                        .share_mode(1)
                        .open(arg)
                        .map_err(|_| "Could not pin worker input")?,
                );
            }
        }
        Ok(Self {
            argv,
            _locks: locks,
            tools,
            count,
            idle: Duration::from_secs(idle),
            timeout: Duration::from_secs(timeout),
            name: name.into(),
        })
    }
}
fn keys(v: &V, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}
fn handshake(r: &V, protocol: &str) -> bool {
    let cap = &r["capabilities"];
    keys(
        r,
        &[
            "serverInfo",
            "protocolVersion",
            "capabilities",
            "instructions",
        ],
    ) && r["serverInfo"]["name"].is_string()
        && r["serverInfo"]["version"].is_string()
        && r["protocolVersion"] == protocol
        && keys(cap, &["tools", "experimental"])
        && (cap["tools"] == json!({}) || cap["tools"] == json!({"listChanged":false}))
        && keys(&cap["experimental"], &[CONTRACT])
        && cap["experimental"][CONTRACT] == true
}
fn allowed_catalog(r: &V, approved: &HashSet<String>) -> Option<V> {
    if !keys(r, &["tools"]) {
        return None;
    }
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for t in r["tools"].as_array()? {
        let name = t["name"].as_str()?;
        if !seen.insert(name) {
            return None;
        }
        if !approved.contains(name) {
            continue;
        }
        let a = &t["annotations"];
        if a["readOnlyHint"] != true
            || a["destructiveHint"] != false
            || a["idempotentHint"] != true
            || a["openWorldHint"] != false
            || t["inputSchema"]["type"] != "object"
            || !keys(
                t,
                &[
                    "name",
                    "title",
                    "description",
                    "inputSchema",
                    "outputSchema",
                    "annotations",
                ],
            )
            || !keys(
                a,
                &[
                    "title",
                    "readOnlyHint",
                    "destructiveHint",
                    "idempotentHint",
                    "openWorldHint",
                ],
            )
        {
            return None;
        }
        list.push(t.clone());
    }
    (list.len() == approved.len()).then(|| json!({"tools":list}))
}

struct PrivateDir(PathBuf);
impl Drop for PrivateDir {
    fn drop(&mut self) {
        // Never recursively remove user or worker files.
        let _ = fs::remove_dir(&self.0);
    }
}
struct Job {
    id: V,
    params: V,
    deadline: Instant,
    bytes: usize,
}
enum Stage {
    Init,
    List,
    Ready,
}
struct Worker {
    tree: Tree,
    _dir: PrivateDir,
    input: SyncSender<V>,
    gen: u64,
    stage: Stage,
    job: Option<Job>,
    wire: u64,
    since: Instant,
}

// Enforce a much smaller frame limit than the general proxy. A blocked worker
// pipe never stops the owner loop from processing cancellation or timeouts.
fn listen(input: impl Read + Send + 'static, gen: Option<u64>, tx: SyncSender<Event>) {
    thread::spawn(move || {
        let mut buf = BufReader::new(input);
        loop {
            let mut line = Vec::new();
            if !matches!(buf.by_ref().take((FRAME+1) as u64).read_until(b'\n',&mut line),Ok(n) if n>0 && n<=FRAME)
            {
                break;
            }
            let Ok(v) = serde_json::from_slice::<V>(&line) else {
                if gen.is_some() {
                    break;
                }
                if tx.send(Event::Invalid).is_err() {
                    return;
                }
                continue;
            };
            let msg = match gen {
                Some(g) => Event::Server(g, v, Vec::new()),
                None => Event::Agent(v, line),
            };
            if tx.send(msg).is_err() {
                return;
            }
        }
        let _ = tx.send(gen.map(Event::Gone).unwrap_or(Event::End));
    });
}
impl Worker {
    fn start(config: &Config, gen: u64, proto: &str, tx: &SyncSender<Event>) -> Result<Self> {
        let path = env::temp_dir().join(format!(
            "SleepyRAM-{}-{}-{}",
            std::process::id(),
            now().to_bits(),
            gen
        ));
        validate(&path)?;
        fs::create_dir(&path).map_err(|_| "Worker profile unavailable")?;
        let dir = PrivateDir(path);
        let mut cmd = Command::new(&config.argv[0]);
        cmd.args(&config.argv[1..])
            .env_clear()
            .current_dir(&dir.0)
            .stderr(Stdio::null());
        for key in ["SystemRoot", "WINDIR", "SystemDrive"] {
            if let Some(v) = env::var_os(key) {
                cmd.env(key, v);
            }
        }
        for key in [
            "TEMP",
            "TMP",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "HOME",
        ] {
            cmd.env(key, &dir.0);
        }
        let mut tree = Tree::launch(cmd)?;
        let mut stdin = tree.child.stdin.take().unwrap();
        listen(tree.child.stdout.take().unwrap(), Some(gen), tx.clone());
        let (input, rx) = mpsc::sync_channel::<V>(4);
        let gone = tx.clone();
        thread::spawn(move || {
            for v in rx {
                if send(&mut stdin, &v).is_err() {
                    let _ = gone.send(Event::Gone(gen));
                    break;
                }
            }
        });
        input.try_send(request(INIT,"initialize",json!({"protocolVersion":proto,"clientInfo":{"name":"SleepyRAM","version":"1"},"capabilities":{}}))).map_err(|_|"Worker unavailable")?;
        Ok(Self {
            tree,
            _dir: dir,
            input,
            gen,
            stage: Stage::Init,
            job: None,
            wire: 0,
            since: Instant::now(),
        })
    }
    fn issue(&mut self, serial: &mut u64) -> Result<()> {
        if let Some(job) = &mut self.job {
            *serial += 1;
            self.wire = *serial;
            let msg = json!({"jsonrpc":"2.0","method":"tools/call","id":self.wire,"params":job.params.take()});
            self.input.try_send(msg).map_err(|_| "Worker unavailable")?;
        }
        Ok(())
    }
}
struct Pool {
    cfg: Config,
    tx: SyncSender<Event>,
    base: PathBuf,
    beat: PathBuf,
    workers: Vec<Worker>,
    waiting: VecDeque<Job>,
    seq: u64,
    init: Option<V>,
    protocol: String,
    hello: V,
    catalog: V,
    visible: V,
    initialized: bool,
    disabled: bool,
    last_order: f64,
    last_nap: f64,
    last: f64,
    held: f64,
    priority: String,
    dirty: bool,
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.workers.clear();
        let _ = fs::remove_file(&self.beat);
    }
}
impl Pool {
    fn spawn(&mut self) -> Result<()> {
        self.seq += 1;
        let w = Worker::start(&self.cfg, self.seq, &self.protocol, &self.tx)?;
        self.workers.push(w);
        self.dirty = true;
        Ok(())
    }
    fn jobs(&self) -> impl Iterator<Item = &Job> {
        self.waiting
            .iter()
            .chain(self.workers.iter().filter_map(|w| w.job.as_ref()))
    }
    fn reject_all(&mut self) -> Result<()> {
        self.disabled = true;
        self.dirty = true;
        let mut failed: Vec<_> = self.jobs().map(|j| j.id.clone()).collect();
        if let Some(id) = self.init.take() {
            failed.push(id)
        }
        self.workers.clear();
        self.waiting.clear();
        for id in failed {
            err(
                &id,
                "Worker contract changed or unsupported. Pool closed without replay.",
            )?
        }
        Ok(())
    }
    fn lost(&mut self, i: usize) -> Result<()> {
        self.dirty = true;
        let worker = self.workers.swap_remove(i);
        if self.init.is_some() {
            return self.reject_all();
        }
        if let Some(j) = worker.job.as_ref() {
            err(&j.id, "Worker stopped or timed out. Call not retried.")?
        }
        Ok(())
    }
    fn schedule(&mut self) -> Result<()> {
        while !self.waiting.is_empty() {
            let index = self
                .workers
                .iter()
                .position(|w| w.job.is_none() && matches!(w.stage, Stage::Ready));
            let i = if let Some(i) = index {
                i
            } else if self.workers.len() < self.cfg.count {
                if self.spawn().is_err() {
                    err(&self.waiting.pop_front().unwrap().id, "Worker unavailable")?;
                    continue;
                }
                self.workers.len() - 1
            } else {
                break;
            };
            let w = &mut self.workers[i];
            w.job = self.waiting.pop_front();
            if w.job.as_ref().is_some_and(|j| Instant::now() >= j.deadline) {
                self.lost(i)?;
                continue;
            }
            if matches!(w.stage, Stage::Ready) && w.issue(&mut self.seq).is_err() {
                self.lost(i)?
            }
        }
        Ok(())
    }
    fn agent(&mut self, v: V, bytes: usize) -> Result<()> {
        let m = method(&v);
        let id = &v["id"];
        let p = &v["params"];
        if !keys(&v, &["jsonrpc", "id", "method", "params"])
            || v["jsonrpc"] != "2.0"
            || m.is_empty()
        {
            return err(&V::Null, "Expected a plain JSON-RPC request");
        }
        if v.get("id").is_none() {
            if m == "notifications/initialized"
                && !self.hello.is_null()
                && self.init.is_none()
                && !self.disabled
            {
                self.initialized = true;
            } else if m == "notifications/cancelled" && keys(p, &["requestId", "reason"]) {
                let cancel = &p["requestId"];
                if self.init.as_ref() == Some(cancel) {
                    return self.reject_all();
                }
                self.waiting.retain(|j| j.id != *cancel);
                // A cancelled worker is never reused. Its late messages have an obsolete generation.
                self.workers
                    .retain(|w| !w.job.as_ref().is_some_and(|j| j.id == *cancel));
                self.dirty = true;
            }
            return Ok(());
        }
        if !(id.is_i64() || id.is_u64() || id.as_str().is_some_and(|s| s.len() <= 256)) {
            return err(&V::Null, "Invalid request ID");
        }
        if self.disabled {
            return err(id, "Pool closed. Start a new session.");
        }
        if self.init.as_ref() == Some(id) || self.jobs().any(|j| j.id == *id) {
            return err(&V::Null, "Request ID already in use");
        }
        if m == "initialize" && self.protocol.is_empty() {
            if !PROTOS.contains(&proto(&v))
                || !keys(p, &["protocolVersion", "capabilities", "clientInfo"])
                || p["capabilities"] != json!({})
            {
                return err(
                    id,
                    "Pool requires a supported protocol and empty client capabilities",
                );
            }
            self.protocol = proto(&v).into();
            self.init = Some(id.clone());
            if self.spawn().is_err() {
                return self.reject_all();
            }
            return Ok(());
        }
        if !self.initialized {
            return err(id, "Complete the pool handshake first");
        }
        let empty = p.is_null() || p == &json!({});
        if m == "ping" && empty {
            return response(id, &json!({}));
        }
        if m == "tools/list" && empty {
            return response(id, &self.visible);
        }
        if m != "tools/call"
            || !keys(p, &["name", "arguments"])
            || !p["name"]
                .as_str()
                .is_some_and(|s| self.cfg.tools.contains(s))
            || p.get("arguments").is_some_and(|x| !x.is_object())
        {
            return err(
                id,
                "Only allowlisted stateless calls without session metadata are supported",
            );
        }
        if self.jobs().count() >= LIMIT
            || self.jobs().map(|j| j.bytes).sum::<usize>() + bytes > 16 * 1024 * 1024
        {
            return err(id, "Worker pool is full");
        }
        self.last = now();
        self.waiting.push_back(Job {
            id: id.clone(),
            params: p.clone(),
            deadline: Instant::now() + self.cfg.timeout,
            bytes,
        });
        self.schedule()
    }
    fn server(&mut self, gen: u64, v: V) -> Result<()> {
        let Some(i) = self.workers.iter().position(|w| w.gen == gen) else {
            return Ok(());
        };
        // Reject callbacks, session changes, catalog changes and unsolicited responses.
        if v["jsonrpc"] != "2.0"
            || !keys(&v, &["id", "jsonrpc", "result", "error"])
            || v.get("result").is_some() == v.get("error").is_some()
        {
            return self.reject_all();
        }
        let r = &v["result"];
        let w = &mut self.workers[i];
        // Do not hand a queued call to a slow replica after its deadline or
        // accept a late response that happened to win the timer race.
        if w.job.as_ref().is_some_and(|j| Instant::now() >= j.deadline)
            || (!matches!(w.stage, Stage::Ready) && w.since.elapsed() >= self.cfg.timeout)
        {
            return self.lost(i);
        }
        match w.stage {
            Stage::Init => {
                if v["id"] != INIT
                    || !handshake(r, &self.protocol)
                    || (!self.hello.is_null() && self.hello != *r)
                {
                    return self.reject_all();
                }
                if self.hello.is_null() {
                    self.hello = r.clone()
                }
                w.stage = Stage::List;
                if w.input
                    .try_send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                    .is_err()
                    || w.input
                        .try_send(request(LIST, "tools/list", json!({})))
                        .is_err()
                {
                    return self.lost(i);
                }
            }
            Stage::List => {
                if v["id"] != LIST || (!self.catalog.is_null() && self.catalog != *r) {
                    return self.reject_all();
                }
                if let Some(id) = self.init.as_ref() {
                    let Some(list) = allowed_catalog(r, &self.cfg.tools) else {
                        return self.reject_all();
                    };
                    self.visible = list;
                    self.catalog = r.clone();
                    response(
                        id,
                        &json!({"protocolVersion":self.protocol,"serverInfo":{"name":"SleepyRAM Pool","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}}),
                    )?;
                    self.init = None;
                }
                w.stage = Stage::Ready;
                w.since = Instant::now();
                self.dirty = true;
                if w.issue(&mut self.seq).is_err() {
                    return self.lost(i);
                }
            }
            Stage::Ready => {
                if w.job.is_none() || v["id"].as_u64() != Some(w.wire) {
                    return self.reject_all();
                }
                if v.get("error").is_none()
                    && (!keys(r, &["content", "structuredContent", "isError"])
                        || r.get("isError").is_some_and(|v| !v.is_boolean())
                        || r.get("structuredContent").is_some_and(|v| !v.is_object())
                        || !r["content"].as_array().is_some_and(|a| {
                            a.iter().all(|c| {
                                c["type"] == "text"
                                    && c["text"].is_string()
                                    && keys(c, &["type", "text"])
                            })
                        }))
                {
                    return self.reject_all();
                }
                let job = w.job.take().unwrap();
                if v.get("error").is_some() {
                    err(&job.id, "Worker returned an error. Call not retried.")?
                } else {
                    response(&job.id, r)?
                }
                w.since = Instant::now();
                self.last = now();
            }
        }
        Ok(())
    }
    fn maintain(&mut self, control: bool) -> Result<()> {
        let instant = Instant::now();
        let mut keep = VecDeque::new();
        for j in self.waiting.drain(..) {
            if instant >= j.deadline {
                err(&j.id, "Queued request timed out")?
            } else {
                keep.push_back(j)
            }
        }
        self.waiting = keep;
        for i in (0..self.workers.len()).rev() {
            let w = &self.workers[i];
            if w.job.as_ref().is_some_and(|j| instant >= j.deadline)
                || (!matches!(w.stage, Stage::Ready) && w.since.elapsed() >= self.cfg.timeout)
            {
                self.lost(i)?;
            }
        }
        self.schedule()?;
        if !control {
            return Ok(());
        }
        let t = now();
        let mut idle = self.cfg.idle;
        let order = read(
            &self
                .base
                .join("orders")
                .join(format!("{}.json", std::process::id())),
        );
        let stamp = order["at"].as_f64().unwrap_or_default();
        if stamp > self.last_order && (t - 60. ..=t + 5.).contains(&stamp) {
            self.last_order = stamp;
            self.held = order["keep_until"]
                .as_f64()
                .filter(|x| *x > t && *x <= t + 3600.)
                .unwrap_or(0.);
            if order["sleep"] == true {
                idle = Duration::ZERO
            }
            self.dirty = true;
        }
        let nap = read(&self.base.join("nap.json"));
        let at = nap["requested_at"].as_f64().unwrap_or_default();
        if at > self.last_nap && (t - 60. ..=t + 5.).contains(&at) {
            self.last_nap = at;
            idle = idle.min(Duration::from_secs(
                nap["min_idle_seconds"].as_u64().unwrap_or(60),
            ));
        }
        let before = self.workers.len();
        if self.held <= t {
            self.workers.retain(|w| {
                w.job.is_some() || !matches!(w.stage, Stage::Ready) || w.since.elapsed() < idle
            })
        }
        let level = policy_value(&read(&self.base.join("policy.json")));
        if self.priority != level || self.dirty || before != self.workers.len() {
            self.priority = level.into();
            self.publish()?;
        }
        Ok(())
    }
    fn publish(&mut self) -> Result<()> {
        let t = now();
        let count = self.workers.len();
        let mut rss = 0;
        let mut ok = count > 0;
        for w in &self.workers {
            let (bytes, applied) = w.tree.measure(&self.priority);
            rss += bytes;
            ok &= applied;
        }
        let busy = self.jobs().count() + usize::from(self.init.is_some());
        let pid = std::process::id();
        let state = if count == 0 {
            "asleep"
        } else if busy > 0 {
            "busy"
        } else {
            "awake"
        };
        let record = json!({"server":self.cfg.name,"client":"pool","scope":"","gateway_pid":pid,
            "child_pid":self.workers.first().map(|w|w.tree.child.id()),"workers":count,"limit":self.cfg.count,
            "rss_bytes":rss,"state":state,"in_flight":busy,"updated_at":t,"mode":"on-demand","kept_until":self.held,
            "idle_seconds":(t-self.last).max(0.),"last_call_at":self.last,"priority":self.priority,
            "priority_confirmed":ok,"version":env!("CARGO_PKG_VERSION")});
        self.dirty = publish_heartbeat(&self.beat, &record).is_err();
        Ok(())
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let cfg = Config::parse(args)?;
    let base = root()?;
    let beat = base
        .join("gateways")
        .join(format!("{}.json", std::process::id()));
    let (tx, rx) = mpsc::sync_channel(16);
    let t = now();
    let mut pool = Pool {
        cfg,
        tx: tx.clone(),
        base: base.clone(),
        beat,
        workers: vec![],
        waiting: VecDeque::new(),
        seq: 0,
        init: None,
        protocol: String::new(),
        hello: V::Null,
        catalog: V::Null,
        visible: V::Null,
        initialized: false,
        disabled: false,
        last_order: t,
        last_nap: t,
        last: t,
        held: 0.,
        priority: "normal".into(),
        dirty: true,
    };
    watch(base, tx.clone());
    listen(io::stdin(), None, tx);
    let mut check = Instant::now();
    let mut beat = check;
    loop {
        let mut controls = false;
        match rx.recv_timeout(check.saturating_duration_since(Instant::now())) {
            Ok(Event::End) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Event::Invalid) => err(&V::Null, "Invalid JSON")?,
            Ok(Event::Agent(v, line)) => pool.agent(v, line.len())?,
            Ok(Event::Server(gen, v, _)) => pool.server(gen, v)?,
            Ok(Event::Gone(gen)) => {
                if let Some(i) = pool.workers.iter().position(|w| w.gen == gen) {
                    pool.lost(i)?
                }
            }
            Ok(Event::Controls) | Err(mpsc::RecvTimeoutError::Timeout) => controls = true,
        }
        let instant = Instant::now();
        if instant >= beat {
            pool.dirty = true
        }
        let tick = controls || instant >= check || pool.dirty;
        pool.maintain(tick)?;
        if tick {
            check =
                instant + Duration::from_millis(if pool.workers.is_empty() { 1500 } else { 200 });
            if instant >= beat {
                beat = instant + Duration::from_secs(if pool.workers.is_empty() { 5 } else { 1 });
            }
        }
    }
    Ok(())
}
