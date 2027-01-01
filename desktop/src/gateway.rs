//! Newline-delimited MCP proxy. A single event loop owns child lifecycle and request bookkeeping.
mod pool;
use crate::runtime::*;
use serde_json::{json, Value as V};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, Instant},
};
const VERSION: &str = "2025-11-25";
const PROTOS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", VERSION];
const LISTS: [(&str, &str); 4] = [
    ("tools/list", "tools"),
    ("resources/list", "resources"),
    ("resources/templates/list", "resourceTemplates"),
    ("prompts/list", "prompts"),
];

// Private server notification. Handles and cursors belong to this child only.
const HOLD_REQUEST: &str = "zerofoundry.ai/sleepyram/hold";
const HOLD: &str = "notifications/zerofoundry.ai/sleepyram/hold";

#[derive(Default)]
struct Holds {
    keys: HashMap<(String, String), Option<Instant>>,
    expired: std::collections::VecDeque<(String, String)>,
    ttl: Duration,
    overflow: bool,
}
impl Holds {
    fn set(&mut self, scope: &str, key: &str, active: bool) {
        if key.is_empty() || self.overflow {
            return;
        }
        let pair = (scope.to_owned(), key.to_owned());
        if !active {
            self.keys.remove(&pair);
        } else if key.len() > 4096 || self.keys.len() >= 256 && !self.keys.contains_key(&pair) {
            // Never evict an active hold to make space for a new one.
            self.overflow = true;
        } else {
            self.expired.retain(|old| old != &pair);
            let deadline = (scope != "handle").then(|| Instant::now() + self.ttl);
            self.keys.insert(pair, deadline);
        }
    }
    fn expire(&mut self) {
        let now = Instant::now();
        self.keys.retain(|key, deadline| {
            if deadline.is_some_and(|d| d <= now) {
                if self.expired.len() == 256 {
                    self.expired.pop_front();
                }
                self.expired.push_back(key.clone());
                return false;
            }
            true
        });
    }
    // Only the opaque protection state and a bounded remaining time are public.
    fn reason(&self) -> Option<(&'static str, Option<u64>)> {
        if self.overflow || self.keys.values().any(Option::is_none) {
            return Some(("protected", None));
        }
        self.keys.values().flatten().min().map(|end| {
            let seconds = end
                .saturating_duration_since(Instant::now())
                .as_secs_f64()
                .ceil() as u64;
            ("page", Some(seconds))
        })
    }
    fn pinned(&self) -> bool {
        self.overflow || !self.keys.is_empty()
    }
}

enum Event {
    Agent(V, Vec<u8>),
    Server(u64, V, Vec<u8>),
    Controls,
    Gone(u64),
    End,
    Invalid,
}
fn reader(input: impl Read + Send + 'static, gen: Option<u64>, out: SyncSender<Event>) {
    thread::spawn(move || {
        let mut buf = BufReader::with_capacity(64 * 1024, input);
        loop {
            let mut line = Vec::with_capacity(1024);
            if !matches!(buf.by_ref().take(256*1024*1024).read_until(b'\n',&mut line),Ok(n) if n>0&&n<256*1024*1024)
            {
                break;
            }
            let msg = match serde_json::from_slice::<V>(&line) {
                Ok(v) => {
                    if !line.ends_with(b"\n") {
                        line.push(b'\n');
                    }
                    if let Some(i) = gen {
                        Event::Server(i, v, line)
                    } else {
                        Event::Agent(v, line)
                    }
                }
                Err(_) if gen.is_some() => continue,
                Err(_) => Event::Invalid,
            };
            if out.send(msg).is_err() {
                return;
            }
        }
        let _ = out.send(gen.map(Event::Gone).unwrap_or(Event::End));
    });
}
// Watch only the two control directories, never the gateway heartbeat directory.
// A missed wakeup or unsupported filesystem falls back to periodic reconciliation.
fn watch(base: PathBuf, tx: SyncSender<Event>) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        },
        System::Threading::WaitForMultipleObjects,
    };
    let orders = base.join("orders");
    if validate(&orders).is_err() || std::fs::create_dir_all(&orders).is_err() {
        return;
    }
    thread::spawn(move || {
        let mut handles = Vec::new();
        for folder in [base, orders] {
            let path: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
            // The path is NUL terminated. This thread exclusively owns both handles.
            let h = unsafe {
                FindFirstChangeNotificationW(
                    path.as_ptr(),
                    0,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                )
            };
            if h != INVALID_HANDLE_VALUE {
                handles.push(h);
            }
        }
        while !handles.is_empty() {
            let result = unsafe {
                WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, u32::MAX)
            };
            let Some(&h) = handles.get(result.wrapping_sub(WAIT_OBJECT_0) as usize) else {
                break;
            };
            if unsafe { FindNextChangeNotification(h) } == 0 {
                break;
            }
            // The writer publishes via a temporary file and an atomic rename.
            // Wait out the short write burst so opening the old policy does not
            // compete with the rename. Reconciliation still runs on a timer.
            thread::sleep(Duration::from_millis(3));
            if tx.send(Event::Controls).is_err() {
                break;
            }
        }
        for h in handles {
            unsafe {
                FindCloseChangeNotification(h);
            }
        }
    });
}

fn send(stream: impl Write, v: &V) -> Result<()> {
    // A pipe is not a buffered file. Serialize once instead of issuing a system
    // call per key, quote and string fragment.
    let mut line = serde_json::to_vec(v).map_err(|_| "Invalid MCP message")?;
    line.push(b'\n');
    raw(stream, &line)
}
fn raw(mut stream: impl Write, line: &[u8]) -> Result<()> {
    stream
        .write_all(line)
        .and_then(|_| stream.flush())
        .map_err(|_| "MCP stream closed".into())
}
fn emit(v: &V) -> Result<()> {
    send(io::stdout().lock(), v)
}
fn response(id: &V, v: &V) -> Result<()> {
    emit(&json!({"jsonrpc":"2.0","id":id,"result":v}))
}
fn err(id: &V, msg: &str) -> Result<()> {
    emit(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":msg}}))
}
fn method(v: &V) -> &str {
    v["method"].as_str().unwrap_or("")
}
fn proto(v: &V) -> &str {
    v["params"]["protocolVersion"].as_str().unwrap_or("")
}
// An offer can negotiate down. Keep the real reply keyed by the offer and
// require the same selection on wake before forwarding any queued calls.
fn negotiated(offer: &str, result: &V) -> bool {
    result["protocolVersion"].as_str().is_some_and(|selected| {
        PROTOS.contains(&offer) && PROTOS.contains(&selected) && selected <= offer
    })
}
fn request(id: &str, m: &str, p: V) -> V {
    json!({"id":id,"method":m,"params":p,"jsonrpc":"2.0"})
}
#[test]
fn protocol_selection_is_bounded() {
    for requested in PROTOS {
        for selected in PROTOS {
            assert_eq!(
                negotiated(requested, &json!({"protocolVersion":selected})),
                selected <= requested
            );
        }
    }
    assert!(!negotiated("unknown", &json!({"protocolVersion":VERSION})));
    assert!(!negotiated(VERSION, &json!({"protocolVersion":"unknown"})));
    assert!(!negotiated(VERSION, &V::Null));
}
const STATELESS: &str = "ai.zerofoundry.sleepyram/stateless";
fn restart_allowed(caps: &V, automatic: bool) -> bool {
    let Some(object) = caps.as_object() else {
        return false;
    };
    match object.get("experimental") {
        None => !automatic,
        Some(V::Object(map)) if map.is_empty() => !automatic,
        Some(V::Object(map)) => map.len() == 1 && map.get(STATELESS) == Some(&V::Bool(true)),
        _ => false,
    }
}
#[test]
fn only_explicit_restart_declarations_enable_automatic_sleep() {
    for caps in [json!({}), json!({"experimental":{}})] {
        assert!(!restart_allowed(&caps, true));
        assert!(restart_allowed(&caps, false));
    }
    for value in [json!(false), json!("yes"), V::Null, json!(1)] {
        let caps = json!({"experimental":{(STATELESS):value}});
        assert!(!restart_allowed(&caps, true) && !restart_allowed(&caps, false));
    }
    assert!(!restart_allowed(
        &json!({"experimental":{(STATELESS):true,"other":true}}),
        true
    ));
    assert!(restart_allowed(
        &json!({"experimental":{(STATELESS):true}}),
        true
    ));
}
fn catalog_hello(r: &V) -> V {
    let ok = r["capabilities"].as_object().is_some_and(|c| {
        c.keys().all(|k| {
            matches!(
                k.as_str(),
                "tools" | "resources" | "prompts" | "logging" | "completions"
            ) || (k == "experimental" && restart_allowed(&r["capabilities"], false))
        })
    });
    json!({"protocolVersion":r["protocolVersion"],"serverInfo":r["serverInfo"],"instructions":r["instructions"].as_str().unwrap_or(""),"capabilities":r["capabilities"],"cacheable":ok})
}
// Heartbeats are disposable observations. Publish whole JSON records to readers,
// but do not force a disk flush on the request path. Config, catalog and backup
// writes still use runtime::save/replace with durable file synchronization.
fn publish_heartbeat(path: &std::path::Path, record: &V) -> Result<()> {
    use std::fs;
    validate(path)?;
    let dir = path.parent().ok_or("Missing gateway directory")?;
    fs::create_dir_all(dir).map_err(|_| "Gateway directory unavailable")?;
    let temp = dir.join(format!(
        ".beat-{}-{}.tmp",
        std::process::id(),
        now().to_bits()
    ));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|_| "Cannot create heartbeat")?;
    let result = serde_json::to_vec(record)
        .map_err(io::Error::other)
        .and_then(|bytes| file.write_all(&bytes));
    drop(file);
    if result.is_ok() && fs::rename(&temp, path).is_ok() {
        return Ok(());
    }
    // A reader may briefly prevent replacement. Keep the last complete
    // heartbeat and let the next periodic tick refresh it, without blocking RPC.
    let _ = fs::remove_file(temp);
    Err("Heartbeat update deferred".into())
}

struct Gateway {
    base: PathBuf,
    beat: PathBuf,
    catalog: PathBuf,
    cat: V,
    name: String,
    client: String,
    scope: String,
    argv: Vec<String>,
    idle: f64,
    timeout: f64,
    stateful: bool,
    automatic: bool,
    changed_config: bool,
    tcp_hold: Option<(Instant, bool)>,
    refresh: bool,
    tx: SyncSender<Event>,
    child: Option<Tree>,
    gen: u64,
    hello: Option<V>,
    direct: bool,
    starting: Option<Instant>,
    // Do not hold both a parsed payload and a second full copy during startup.
    queued: VecDeque<(V, Vec<u8>)>,
    queued_bytes: usize,
    refresh_again: bool,
    list_id: String,
    pending: HashMap<String, V>,
    prompts: HashSet<String>,
    holds: Holds,
    subscriptions: HashSet<String>,
    last: f64,
    last_nap: f64,
    last_order: f64,
    held: f64,
    last_beat: f64,
    priority: String,
    page: usize,
    items: Vec<V>,
    pages: u32,
    changed: bool,
    ready: bool,
}
impl Gateway {
    fn spawn(&mut self) -> Result<()> {
        let mut child = Tree::start(&self.argv)?;
        self.gen += 1;
        reader(
            child.child.stdout.take().unwrap(),
            Some(self.gen),
            self.tx.clone(),
        );
        self.child = Some(child);
        self.last = now();
        self.last_beat = 0.;
        if !self.direct {
            self.starting = Some(Instant::now());
            let mut init = self.hello.clone().ok_or("Missing initialize request")?;
            init["id"] = json!("sleepy:init");
            self.down(&init)?;
        }
        Ok(())
    }
    fn stop(&mut self) {
        self.gen += 1;
        self.child = None;
        self.tcp_hold = None;
        self.starting = None;
        self.queued.clear();
        self.queued_bytes = 0;
        self.refresh_again = false;
        self.list_id.clear();
        self.pending.clear();
        self.prompts.clear();
        self.subscriptions.clear();
        self.holds.keys.clear();
        self.holds.overflow = false;
        self.last_beat = 0.;
        self.ready = false;
        self.page = 4;
        self.items.clear();
        self.changed = false;
    }
    // A request in pending may already have committed a write. Never replay
    // it, and never send a lost session's next request to another process.
    fn disconnected(&self) -> String {
        const LOST: &str =
            "Server disconnected. The session ended. Reconnect to start a new session.";
        const UNKNOWN: &str =
            "Server disconnected before replying. The outcome is unknown. Check before retrying.";
        const UNSENT: &str = "Server disconnected during startup. The request was not sent.";
        for q in self.pending.values() {
            let _ = err(&q["id"], UNKNOWN);
        }
        for (q, _) in &self.queued {
            if let Some(id) = q.get("id").filter(|id| !id.is_null()) {
                let _ = err(id, UNSENT);
            }
        }
        LOST.into()
    }
    fn down(&mut self, v: &V) -> Result<()> {
        let input = self
            .child
            .as_mut()
            .and_then(|t| t.child.stdin.as_mut())
            .ok_or("No active server")?;
        send(input, v).map_err(|_| self.disconnected())
    }
    fn forward(&mut self, v: V, line: &[u8]) -> Result<()> {
        if v.get("id").is_some() && !method(&v).is_empty() {
            let id = v["id"].to_string();
            if self.pending.contains_key(&id)
                || (!self.list_id.is_empty() && v["id"] == self.list_id)
            {
                return err(&v["id"], "Request ID already in flight");
            }
            self.pending.insert(id,json!({"id":v["id"],"method":method(&v),"uri":v["params"]["uri"],"cursor":v["params"]["cursor"]}));
        }
        self.last = now();
        let input = self
            .child
            .as_mut()
            .and_then(|t| t.child.stdin.as_mut())
            .ok_or("No active server")?;
        raw(input, line).map_err(|_| self.disconnected())
    }
    fn save_cat(&self) -> Result<()> {
        save(&self.catalog, &self.cat)
    }
    fn agent(&mut self, v: V, line: Vec<u8>) -> Result<()> {
        let m = method(&v);
        if m.is_empty() && v.get("id").is_some() {
            self.prompts.remove(&v["id"].to_string());
        }
        if LISTS.iter().any(|l| l.0 == m) {
            self.holds.expire();
            if let Some(cursor) = v["params"]["cursor"].as_str() {
                if self
                    .holds
                    .expired
                    .iter()
                    .any(|(op, key)| op == m && key == cursor)
                {
                    return emit(&json!({"jsonrpc":"2.0","id":v["id"],"error":{
                        "code":-32602,"message":"Cursor expired. Restart from the first page without a cursor."
                    }}));
                }
            }
        }
        if self.hello.is_none() {
            let p = proto(&v);
            self.direct = self.stateful
                || self.automatic
                || m != "initialize"
                || !negotiated(p, &self.cat["handshakes"][p])
                || self.cat["handshakes"][p]["cacheable"] != true
                || !self.cat["tools"].is_array();
            self.hello = Some(v.clone());
            if self.direct {
                if let Err(e) = self.spawn() {
                    if let Some(id) = v.get("id") {
                        err(id, "Server could not start. The request was not sent.")?;
                    }
                    return Err(e);
                }
            }
        }
        // Direct connections still forward cancellation, but a cancelled
        // request must not get a second reply when the server later exits.
        if self.direct {
            if m == "notifications/cancelled" {
                self.pending.remove(&v["params"]["requestId"].to_string());
            }
            return self.forward(v, &line);
        }
        if m == "initialize" {
            let mut hello = self.cat["handshakes"][proto(&v)].clone();
            if let Some(h) = hello.as_object_mut() {
                h.remove("cacheable");
            }
            if hello["capabilities"]["tools"].is_object() {
                hello["capabilities"]["tools"]["listChanged"] = json!(true)
            }
            hello["instructions"] = json!(format!(
                "{}\nStarts on demand. The first call may take a moment.",
                hello["instructions"].as_str().unwrap_or("")
            ));
            return response(&v["id"], &hello);
        }
        if m == "notifications/initialized" {
            return Ok(());
        }
        if m == "ping" {
            return response(&v["id"], &json!({}));
        }
        if m == "notifications/cancelled" {
            let id = &v["params"]["requestId"];
            self.queued.retain(|(x, _)| x.get("id") != Some(id));
            self.queued_bytes = self.queued.iter().map(|(_, line)| line.len()).sum();
            self.pending.remove(&id.to_string());
            if self.starting.is_some() && self.queued.is_empty() && !self.holds.pinned() {
                self.stop();
                return Ok(());
            }
            return if self.child.is_some() {
                self.down(&v)
            } else {
                Ok(())
            };
        }
        if self.child.is_none() && v["params"]["cursor"].is_null() {
            if m == "tools/list" {
                return response(&v["id"], &json!({"tools":self.cat["tools"]}));
            }
            if LISTS.iter().any(|x| x.0 == m) && self.cat[m].is_object() {
                return response(&v["id"], &self.cat[m]);
            }
            if m == "logging/setLevel" {
                return response(&v["id"], &json!({}));
            }
            if m.is_empty() || v.get("id").is_none() {
                return Ok(());
            }
        }
        if self.child.is_none() {
            if let Err(e) = self.spawn() {
                self.stop();
                return err(&v["id"], &e);
            }
        }
        if self.starting.is_some() {
            if let Some(id) = v.get("id").filter(|_| !m.is_empty()) {
                if self.queued.iter().any(|(old, _)| old.get("id") == Some(id)) {
                    return err(id, "Request ID already in flight");
                }
            }
            // Responses to server requests during initialization must bypass
            // the work queue or both peers can wait for one another forever.
            if m.is_empty() {
                return self.forward(v, &line);
            }
            if self.queued.len() >= 512
                || self.queued_bytes.saturating_add(line.len()) > 256 * 1024 * 1024
            {
                return err(&v["id"], "Too much pending work during startup");
            }
            self.queued_bytes += line.len();
            self.queued.push_back((json!({"id":v["id"],"method":m,"params":{"uri":v["params"]["uri"],"cursor":v["params"]["cursor"]}}),line));
            return Ok(());
        }
        self.forward(v, &line)
    }
    fn next_page(&mut self, cursor: V) -> Result<()> {
        while self.page < LISTS.len() {
            let (m, _) = LISTS[self.page];
            let cap = m.split('/').next().unwrap();
            let p = proto(self.hello.as_ref().unwrap());
            if self.cat["handshakes"][p]["capabilities"].get(cap).is_none() {
                self.page += 1;
                continue;
            }
            self.pages += 1;
            if self.pages > 1000 {
                return Err("Excessive catalog pagination".into());
            }
            self.list_id = format!("sleepy:list:{}:{}", self.gen, self.pages);
            while self.pending.contains_key(&json!(self.list_id).to_string()) {
                self.list_id.push('_');
            }
            return self.down(&request(
                &self.list_id,
                m,
                if cursor.is_null() {
                    json!({})
                } else {
                    json!({"cursor":cursor})
                },
            ));
        }
        self.list_id.clear();
        self.save_cat()?;
        self.ready = true;
        if self.refresh_again {
            self.refresh_again = false;
            self.page = 0;
            self.pages = 0;
            self.changed = true;
            return self.next_page(V::Null);
        }
        if self.changed {
            self.changed = false;
            emit(&json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"}))?
        }
        Ok(())
    }
    fn server(&mut self, v: V, line: &[u8]) -> Result<()> {
        let m = method(&v);
        if !m.is_empty() {
            if m == HOLD || m == HOLD_REQUEST {
                // This event loop owns sleep decisions. Record protection before
                // writing an acknowledgement. A server must wait before opening.
                let request = m == HOLD_REQUEST
                    && (v["id"].is_string() || v["id"].is_i64() || v["id"].is_u64());
                if request && (self.refresh || self.starting.is_some()) {
                    return self.down(&json!({"jsonrpc":"2.0","id":v["id"],"error":{
                        "code":-32603,"message":"Wait for startup to finish before opening a resource."
                    }}));
                }
                let valid = request || (m == HOLD && v.get("id").is_none());
                let key = v["params"]["key"].as_str().unwrap_or("");
                let active = v["params"]["active"].as_bool();
                if !valid || key.is_empty() || active.is_none() {
                    self.holds.overflow = true; // ambiguous protection, fail closed
                } else if let Some(active) = active {
                    self.holds.set("handle", key, active);
                }
                self.last = now();
                self.last_beat = 0.;
                if v.get("id").is_some() {
                    let mut answer = json!({"jsonrpc":"2.0","id":v["id"]});
                    if self.holds.overflow {
                        answer["error"] = json!({"code":-32602,"message":"Protection unavailable. Do not open the resource."});
                    } else {
                        answer["result"] = json!({"active":active});
                    }
                    self.down(&answer)?;
                }
                return Ok(());
            }
            if !self.refresh && v.get("id").is_some() {
                self.prompts.insert(v["id"].to_string());
            } else if m == "notifications/cancelled" {
                self.prompts.remove(&v["params"]["requestId"].to_string());
            }
            if !self.direct && m == "notifications/tools/list_changed" {
                if self.starting.is_some() || self.page < LISTS.len() {
                    self.refresh_again = true;
                    return Ok(());
                }
                self.page = 0;
                self.pages = 0;
                self.items.clear();
                self.changed = true;
                return self.next_page(V::Null);
            }
            return if self.refresh {
                Ok(())
            } else {
                raw(io::stdout().lock(), line)
            };
        }
        let r = &v["result"];
        if !self.direct && self.starting.is_some() && v["id"] == "sleepy:init" {
            let p = proto(self.hello.as_ref().unwrap()).to_string();
            if !negotiated(&p, r)
                || (!self.refresh
                    && (self.cat["handshakes"][&p]["protocolVersion"] != r["protocolVersion"]
                        || self.cat["handshakes"][&p]["capabilities"] != r["capabilities"]))
            {
                if let Some(h) = self.cat["handshakes"].as_object_mut() {
                    h.remove(&p);
                }
                self.save_cat()?;
                if self.refresh {
                    return Err("Incompatible protocol".into());
                }
                for (q, _) in &self.queued {
                    err(
                        &q["id"],
                        "Server protocol changed. Please restart the AI agent.",
                    )?
                }
                self.stop();
                return Ok(());
            }
            self.cat["handshakes"][&p] = catalog_hello(r);
            self.down(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
            if self.refresh {
                self.page = 0;
                return self.next_page(V::Null);
            }
            self.starting = None;
            self.queued_bytes = 0;
            while let Some((q, bytes)) = self.queued.pop_front() {
                self.forward(q, &bytes)?
            }
            if self.refresh_again {
                self.refresh_again = false;
                self.page = 0;
                self.pages = 0;
                self.changed = true;
                return self.next_page(V::Null);
            }
            return Ok(());
        }
        if self.page < LISTS.len() && v["id"] == self.list_id {
            let (method, key) = LISTS[self.page];
            if let Some(arr) = r[key].as_array() {
                self.items.extend(arr.iter().cloned());
                if r["nextCursor"].as_str().is_some_and(|s| !s.is_empty()) {
                    return self.next_page(r["nextCursor"].clone());
                }
                let items = std::mem::take(&mut self.items);
                if key == "tools" {
                    self.cat[key] = json!(items)
                } else {
                    self.cat[method] = json!({(key):items})
                }
            } else if self.page == 0 && self.refresh {
                return Err("Tool listing failed".into());
            }
            self.page = if self.changed { 4 } else { self.page + 1 };
            self.pages = 0;
            return self.next_page(V::Null);
        }
        if let Some(q) = self.pending.remove(&v["id"].to_string()) {
            self.last = now();
            let op = method(&q);
            if r.is_object() {
                if op == "initialize" && self.direct {
                    let p = proto(self.hello.as_ref().unwrap());
                    if negotiated(p, r) {
                        let mut record = catalog_hello(r);
                        if !restart_allowed(&r["capabilities"], self.automatic) {
                            record["cacheable"] = json!(false);
                        }
                        self.cat["handshakes"][p] = record
                    } else if let Some(records) = self.cat["handshakes"].as_object_mut() {
                        records.remove(p);
                    }
                }
                if LISTS.iter().any(|l| l.0 == op && r[l.1].is_array()) {
                    if let Some(old) = q["cursor"].as_str() {
                        self.holds.set(op, old, false);
                    }
                    if let Some(next) = r["nextCursor"].as_str() {
                        self.holds.set(op, next, true);
                    }
                }
                if LISTS.iter().any(|l| l.0 == op) && q["cursor"].is_null() {
                    if !r["nextCursor"].is_null() {
                        self.cat
                            .as_object_mut()
                            .unwrap()
                            .remove(if op == "tools/list" { "tools" } else { op });
                    } else if op == "tools/list" {
                        self.cat["tools"] = r["tools"].clone()
                    } else {
                        self.cat[op] = r.clone()
                    }
                    if self.save_cat().is_ok()
                        && self.direct
                        && !self.stateful
                        && op == "tools/list"
                        && self.cat["tools"].is_array()
                    {
                        let p = proto(self.hello.as_ref().unwrap());
                        if PROTOS.contains(&p) && self.cat["handshakes"][p]["cacheable"] == true {
                            self.direct = false;
                            self.ready = true;
                        }
                    }
                }
                if let Some(uri) = q["uri"].as_str() {
                    if op == "resources/subscribe" {
                        self.subscriptions.insert(uri.into());
                    }
                    if op == "resources/unsubscribe" {
                        self.subscriptions.remove(uri);
                    }
                }
            }
        }
        raw(io::stdout().lock(), line)
    }
    fn awake_reason(&self, t: f64) -> (&'static str, Option<u64>) {
        if self.child.is_none() {
            return ("asleep", None);
        }
        if self.starting.is_some() {
            return ("starting", None);
        }
        if !self.pending.is_empty() || !self.prompts.is_empty() || self.page < LISTS.len() {
            return ("request", None);
        }
        if self.changed_config {
            return ("review", None);
        }
        if self.stateful {
            return ("kept", None);
        }
        if self.held > t {
            return ("user", None);
        }
        if self.direct {
            return ("connected", None);
        }
        if !self.subscriptions.is_empty() {
            return ("subscription", None);
        }
        if let Some(reason) = self.holds.reason() {
            return reason;
        }
        if let Some((_, verified)) = self.tcp_hold {
            return (if verified { "connection" } else { "checking" }, None);
        }
        ("idle", None)
    }
    fn controls(&mut self) -> Result<()> {
        let t = now();
        let nap = read(&self.base.join("nap.json"));
        let at = nap["requested_at"].as_f64().unwrap_or_default();
        let order = read(
            &self
                .base
                .join("orders")
                .join(format!("{}.json", std::process::id())),
        );
        let stamp = order["at"].as_f64().unwrap_or_default();
        let mut limit = self.idle;
        if at > self.last_nap && at >= t - 60. && at <= t + 5. {
            self.last_nap = at;
            limit = limit.min(nap["min_idle_seconds"].as_u64().unwrap_or(60) as f64)
        }
        if stamp > self.last_order && stamp >= t - 60. && stamp <= t + 5. {
            self.last_order = stamp;
            if order["sleep"] != true {
                self.held = order["keep_until"]
                    .as_f64()
                    .filter(|u| *u > t && *u <= t + 3600.)
                    .unwrap_or(0.);
            } else {
                limit = 0.;
            }
            self.last_beat = 0.;
        }
        self.holds.expire();
        let busy = !self.pending.is_empty()
            || !self.prompts.is_empty()
            || self.starting.is_some()
            || self.page < LISTS.len();
        let protected =
            self.direct || self.stateful || !self.subscriptions.is_empty() || self.holds.pinned();
        if let Some(child) = &self.child {
            // An explicit hold is authoritative. As a fallback, avoid tearing
            // down a live TCP connection owned by the tool or a helper. Never
            // treat a failed snapshot as evidence that a tool is safe to stop.
            let due = !busy && !protected && t >= self.held && t - self.last >= limit;
            let retry = self
                .tcp_hold
                .is_some_and(|(at, _)| at.elapsed() >= Duration::from_secs(2));
            if (due && self.tcp_hold.is_none()) || (retry && !busy && !protected) {
                match child.has_live_tcp() {
                    Some(false) => {
                        self.tcp_hold = None;
                        if due {
                            self.stop();
                        }
                    }
                    result => self.tcp_hold = Some((Instant::now(), result.is_some())),
                }
                self.last_beat = 0.;
            }
        }
        let stay = protected || self.tcp_hold.is_some();
        let policy = policy_value(&read(&self.base.join("policy.json")));
        let interval = if self.child.is_some() { 1.5 } else { 5.0 };
        if t - self.last_beat >= interval || policy != self.priority {
            self.last_beat = t;
            self.priority = policy.into();
            let (rss, ok) = self
                .child
                .as_ref()
                .map(|tr| tr.measure(policy))
                .unwrap_or((0, false));
            let pid = self.child.as_ref().map(|tr| tr.child.id());
            let state = if pid.is_none() {
                "asleep"
            } else if busy {
                "busy"
            } else {
                "awake"
            };
            let (reason, next_page_seconds) = self.awake_reason(t);
            publish_heartbeat(
                &self.beat,
                &json!({"server":self.name,"client":self.client,"scope":self.scope,
        "state":state,"awake_reason":reason,"next_page_seconds":next_page_seconds,"gateway_pid":std::process::id(),"child_pid":pid,"rss_bytes":rss,"priority":policy,
        "priority_confirmed":ok,"in_flight":self.pending.len()+self.queued.len(),"updated_at":t,
        "idle_seconds":pid.map(|_|(t-self.last).max(0.)),"last_call_at":if self.last==0.{None}else{Some(self.last)},
        "mode":if stay{"connected"}else{"on-demand"},"kept_until":self.held,"version":env!("CARGO_PKG_VERSION")}),
            )?;
        }
        Ok(())
    }
}
impl Drop for Gateway {
    fn drop(&mut self) {
        self.stop();
        if !self.refresh {
            let _ = std::fs::remove_file(&self.beat);
        }
    }
}
pub fn run(args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) == Some("worker-pool") {
        return pool::run(&args[1..]);
    }
    if args.get(1).map(String::as_str) == Some("pool") {
        return Err("Use the dedicated worker-pool command.".into());
    }
    let split = args
        .iter()
        .position(|s| s == "--")
        .ok_or("Supply a server after --")?;
    let argv = args[split + 1..].to_vec();
    if argv.is_empty() {
        return Err("Missing server command".into());
    }
    let flags = &args[..split];
    let get = |key: &str, default: &str| {
        flags
            .windows(2)
            .find(|a| a[0] == key)
            .map(|a| a[1].clone())
            .unwrap_or_else(|| default.into())
    };
    let client = get("--client", "local");
    let name = get("--name", "server");
    let scope = get("--scope", "");
    let base = root()?;
    let automatic = flags.iter().any(|s| s == "--automatic");
    let review = get("--review", "");
    let changed = flags.iter().any(|s| s == "--review")
        && (review.is_empty() || !crate::setup::reviewed(flags, &argv, &review));
    let identity = if review.is_empty() && !automatic {
        json!([client, name, scope, argv])
    } else {
        json!([client, name, scope, argv, review, automatic])
    };
    let id = hash(serde_json::to_vec(&identity).unwrap());
    let catalog = base.join("catalogs").join(format!("rust-{id}.json"));
    let mut cat = read(&catalog);
    if !cat["handshakes"].is_object() {
        cat = json!({"handshakes":{}})
    }
    let beat = base
        .join("gateways")
        .join(format!("{}.json", std::process::id()));
    let refresh = flags.iter().any(|s| s == "--refresh");
    let (tx, rx) = mpsc::sync_channel(16);
    let mut g = Gateway {
        base,
        beat,
        catalog,
        cat,
        name,
        client,
        scope,
        argv,
        idle: get("--idle", "600")
            .parse::<u64>()
            .unwrap_or(600)
            .clamp(1, 86400) as f64,
        timeout: get("--startup", "120")
            .parse::<u64>()
            .unwrap_or(120)
            .clamp(1, 3600) as f64,
        stateful: changed || flags.iter().any(|s| s == "--stateful"),
        automatic,
        changed_config: changed,
        tcp_hold: None,
        refresh,
        tx: tx.clone(),
        child: None,
        gen: 0,
        hello: None,
        direct: false,
        starting: None,
        queued: VecDeque::new(),
        queued_bytes: 0,
        refresh_again: false,
        list_id: String::new(),
        pending: HashMap::new(),
        prompts: HashSet::new(),
        holds: Holds {
            ttl: Duration::from_secs(
                get("--cursor-ttl", "900")
                    .parse::<u64>()
                    .unwrap_or(900)
                    .clamp(1, 86400),
            ),
            ..Holds::default()
        },
        subscriptions: HashSet::new(),
        last: 0.,
        last_nap: now(),
        last_order: now(),
        held: 0.,
        last_beat: 0.,
        priority: String::new(),
        page: 4,
        items: vec![],
        pages: 0,
        changed: false,
        ready: false,
    };
    if refresh {
        g.hello = Some(request(
            "init",
            "initialize",
            json!({"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"SleepyRAM","version":"1"}}),
        ));
        g.spawn()?
    } else {
        watch(g.base.clone(), tx.clone());
        reader(io::stdin(), None, tx)
    }
    let mut poll = Instant::now();
    let mut failed_generation = None;
    loop {
        let mut changed = false;
        let cadence = if g.child.is_some() {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(2)
        };
        let mut wait = cadence.saturating_sub(poll.elapsed());
        if g.child.is_some()
            && !g.direct
            && !g.stateful
            && g.pending.is_empty()
            && g.prompts.is_empty()
            && g.starting.is_none()
            && g.subscriptions.is_empty()
            && !g.holds.pinned()
            && g.tcp_hold.is_none()
            && failed_generation.is_none()
            && g.page == LISTS.len()
        {
            let remaining = ((g.last + g.idle).max(g.held) - now()).clamp(0., 2.);
            wait = wait.min(Duration::from_secs_f64(remaining));
        }
        match rx.recv_timeout(wait) {
            Err(mpsc::RecvTimeoutError::Timeout) => changed = true,
            Ok(Event::End) => break,
            Ok(Event::Invalid) => err(&V::Null, "Invalid JSON")?,
            Ok(Event::Controls) => changed = true,
            Ok(Event::Agent(v, bytes)) => g.agent(v, bytes)?,
            Ok(Event::Server(gen, v, bytes)) if gen == g.gen => g.server(v, &bytes)?,
            Ok(Event::Gone(gen)) if gen == g.gen => {
                if refresh {
                    return Err("Server closed during discovery".into());
                }
                // Deliberate naps increment gen before the old pipes close.
                // EOF for the current generation is always an interruption.
                return Err(g.disconnected());
            }
            _ => {}
        }
        if g.refresh && g.ready {
            break;
        }
        if g.starting
            .is_some_and(|t| t.elapsed().as_secs_f64() > g.timeout)
        {
            if refresh {
                return Err("Server initialization timed out".into());
            }
            for (q, _) in &g.queued {
                err(&q["id"], "Server initialization timed out")?
            }
            g.stop();
        }
        if changed || g.last_beat == 0. || poll.elapsed() >= cadence {
            // A helper can inherit stdout and keep the pipe open after the
            // server crashes. Allow buffered replies to drain for one poll.
            // A successful launcher may intentionally hand off to a helper.
            if g.child.as_mut().is_some_and(|tree| {
                tree.child
                    .try_wait()
                    .ok()
                    .flatten()
                    .is_some_and(|status| !status.success())
            }) {
                let since = failed_generation.get_or_insert((g.gen, Instant::now()));
                if since.0 != g.gen {
                    *since = (g.gen, Instant::now());
                }
                if since.1.elapsed() >= cadence {
                    return Err(g.disconnected());
                }
                poll = Instant::now();
                continue;
            }
            if !refresh {
                if let Err(e) = g.controls() {
                    eprintln!("Gateway status: {e}");
                }
            }
            poll = Instant::now()
        }
    }
    Ok(())
}
