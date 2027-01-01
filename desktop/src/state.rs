use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

fn read(p: &Path) -> Option<Value> {
    let m = fs::symlink_metadata(p).ok()?;
    if !m.is_file() || m.len() > 512 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}
pub fn alive(pid: u32) -> bool {
    // Query only. No command line, process name or memory contents are read.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259;
        CloseHandle(h);
        ok
    }
}
fn health(live: &Value, now: f64) -> &'static str {
    match live["time"].as_f64().map(|t| now - t) {
        Some(age) if (0.0..15.0).contains(&age) && live["running"] == true => "Online",
        Some(age) if age >= 15.0 && live["running"] == true => "Stale heartbeat",
        _ => "Offline",
    }
}
const HEARTBEAT_TTL: f64 = 20.0;

// On Windows the directory listing already includes the write time. Skip old
// heartbeats without opening them, but keep the JSON timestamp and PID checks
// authoritative for recent files. Never delete a file a gateway may reuse.
fn expired_file(modified: Option<SystemTime>, now: f64) -> bool {
    modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|t| now - t.as_secs_f64() > HEARTBEAT_TTL + 5.0)
}
fn row(g: &Value, now: f64, exists: impl FnOnce(u32) -> bool) -> Option<Value> {
    let pid = u32::try_from(g["gateway_pid"].as_u64()?).ok()?;
    let age = now - g["updated_at"].as_f64()?;
    let state = g["state"].as_str()?;
    if !(-5.0..=HEARTBEAT_TTL).contains(&age)
        || !matches!(state, "awake" | "busy" | "asleep")
        || !exists(pid)
    {
        return None;
    }
    // Heartbeats are untrusted. Copy only fixed reason codes and a bounded
    // countdown, never identifiers or server-supplied text into Activity.
    let reason = match g["awake_reason"].as_str() {
        Some(
            code @ ("request" | "starting" | "protected" | "subscription" | "page" | "kept"
            | "review" | "connection" | "checking" | "connected" | "user" | "idle"),
        ) => Some(code),
        _ => None,
    };
    let page_left = if reason == Some("page") {
        g["next_page_seconds"]
            .as_u64()
            .filter(|n| *n <= 86400)
            .map(|n| n.saturating_sub(age.max(0.) as u64))
    } else {
        None
    };
    let connected = g["mode"] == "connected";
    let idle = g["idle_seconds"].as_f64().unwrap_or(0.).max(0.);
    let rss = if state == "asleep" {
        Some(0.)
    } else {
        g["rss_bytes"].as_f64().map(|x| x / 1048576.)
    };
    Some(
        json!({"id":pid,"server":g["server"].as_str()?.chars().take(160).collect::<String>(),
        "client":g["client"].as_str().unwrap_or("Local").chars().take(90).collect::<String>(),
        "state":state,"connected":connected,"awake_reason":reason,"page_left":page_left,"mib":rss,"idle":idle as u64,
        "timed":g["kept_until"].is_number(),"held":(g["kept_until"].as_f64().unwrap_or(0.)-now).max(0.).ceil() as u64,
        "priority":if g["priority_confirmed"]==true{g["priority"].as_str()}else{None},
        "eligible":state=="awake" && !connected && idle>=60.0 && g["kept_until"].as_f64().unwrap_or(0.)<=now}),
    )
}
pub fn local() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
}
fn gateway_dir(root: &Path) -> Option<PathBuf> {
    let default = root.join("SleepyRAM");
    let legacy = root.join("PCGuvnah/sleepy");
    let base = if let Some(over) = env::var_os("SLEEPY_RAM_HOME").filter(|v| !v.is_empty()) {
        let real = fs::canonicalize(over).ok()?;
        if !["USERPROFILE", "TEMP"]
            .iter()
            .filter_map(env::var_os)
            .filter_map(|p| fs::canonicalize(p).ok())
            .any(|p| real.starts_with(p))
        {
            return None;
        }
        real
    } else if !default.exists() && legacy.is_dir() {
        legacy
    } else {
        default
    };
    Some(base.join("gateways"))
}
#[derive(Default)]
pub struct History {
    last: std::collections::BTreeMap<(u64, String, String), Vec<(u64, u8)>>,
}
impl History {
    // One minute in memory. Missing heartbeats leave gaps, never invented activity.
    pub fn observe(&mut self, sample: &mut Value, second: u64) {
        self.last.retain(|_, points| {
            points.retain(|(t, _)| second.saturating_sub(*t) <= 60);
            !points.is_empty()
        });
        for r in sample["rows"].as_array_mut().unwrap() {
            let key = (
                r["id"].as_u64().unwrap(),
                r["server"].as_str().unwrap().into(),
                r["client"].as_str().unwrap().into(),
            );
            let points = self.last.entry(key).or_default();
            let level = match r["state"].as_str() {
                Some("busy") => 2,
                Some("awake") => 1,
                _ => 0,
            };
            if points.last().is_some_and(|(t, _)| *t >= second) {
                points.pop();
            }
            points.push((second, level));
            r["trace"] = json!(points
                .iter()
                .map(|(t, l)| (second.saturating_sub(*t), l))
                .collect::<Vec<_>>());
        }
    }
}
pub fn snapshot() -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let root = local();
    let dir = crate::controls::config().ok();
    let get = |name: &str| {
        dir.as_ref()
            .and_then(|p| read(&p.join(name)))
            .unwrap_or(Value::Null)
    };
    let live = get("live.json");
    let focus = get("focus.json");
    let selected = if focus["manual"] == true {
        "Manual"
    } else if focus["game"] == true {
        "Game"
    } else if focus["pid"].is_number() {
        "Window"
    } else {
        "Off"
    };
    let mode = if crate::controls::mode() == "codex" {
        "Auto + Codex"
    } else if crate::controls::mode() == "local" {
        "Local only"
    } else {
        "Off"
    };
    let mut status = health(&live, now);
    if status == "Online"
        && !live["controller_pid"]
            .as_u64()
            .is_some_and(|p| alive(p as u32))
    {
        status = "Offline"
    }
    let mut rows = vec![];
    let mut warning = false;
    if let Some(dir) = gateway_dir(&root) {
        match fs::read_dir(dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().is_some_and(|s| s == "json") {
                        let modified = entry.metadata().and_then(|m| m.modified()).ok();
                        if expired_file(modified, now) {
                            continue;
                        }
                        if let Some(g) = read(&p) {
                            if let Some(v) = row(&g, now, alive) {
                                rows.push(v)
                            }
                        } else {
                            warning = true
                        }
                    }
                }
            }
            Err(e) => warning = e.kind() != std::io::ErrorKind::NotFound,
        }
    } else {
        warning = true
    }
    rows.sort_by(|a, b| a["server"].as_str().cmp(&b["server"].as_str()));
    let mut ram = MEMORYSTATUSEX::default();
    ram.dwLength = std::mem::size_of_val(&ram) as u32;
    let free = unsafe {
        (GlobalMemoryStatusEx(&mut ram) != 0).then_some(ram.ullAvailPhys as f64 / 1073741824.)
    };
    json!({"rows":rows,"view":crate::controls::launch_view(),"mode":mode,"health":status,"live":if status=="Online"{live.clone()}else{Value::Null},"protected":status=="Online"&&live["protected"]==true,"focus":selected,"total":ram.ullTotalPhys as f64/1073741824.,"free":free,"warning":warning,"demo":false,"history_enabled":get("history.json")["enabled"]==true})
}
pub fn fixture() -> Value {
    let mut rows = vec![];
    for (i, (name, client, state, mib)) in [
        ("Files", "Editor", "busy", 46),
        ("Search", "Assistant", "asleep", 0),
        ("Browser", "Browser tools", "awake", 210),
        ("Git", "Editor", "awake", 88),
        ("Notes", "Assistant", "asleep", 0),
        ("Design", "Desktop", "asleep", 0),
        ("Database", "Editor", "asleep", 0),
        ("Docs", "Desktop", "asleep", 0),
    ]
    .iter()
    .enumerate()
    {
        rows.push(json!({"id":i,"server":name,"client":client,"state":state,"mib":mib,"idle":if i==3{124}else{0},"eligible":i==3,"connected":i==2,"timed":i!=2,"held":0}))
    }
    rows[0]["awake_reason"] = json!("request");
    rows[2]["awake_reason"] = json!("protected");
    rows[3]["awake_reason"] = json!("page");
    rows[3]["page_left"] = json!(455);
    rows[3]["connected"] = json!(true);
    rows[3]["eligible"] = json!(false);
    let traces = [
        [0, 0, 1, 2, 1, 1, 1, 1, 1, 1, 2],
        [1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        [1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1],
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [1, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ];
    for (r, trace) in rows.iter_mut().zip(traces) {
        r["trace"] = json!((0..=20)
            .map(|i| (60 - i * 3, trace[i / 2]))
            .collect::<Vec<_>>());
    }
    json!({"rows":rows,"mode":"Local only","health":"Stale heartbeat","free":12.4,"total":32.0,"cpu":23,"focus":"Window","demo":true})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn freshness() {
        let v = json!({"running":true,"time":100});
        assert_eq!(health(&v, 114.99), "Online");
        assert_eq!(health(&v, 115.), "Stale heartbeat");
        assert_eq!(health(&v, 99.), "Offline");
        assert_eq!(
            health(&json!({"running":false,"time":100}), 101.),
            "Offline"
        );
        for age in [15., 60., 86400.] {
            assert_eq!(
                health(&json!({"running":false,"time":100}), 100. + age),
                "Offline"
            );
            assert_eq!(health(&json!({"time":100}), 100. + age), "Offline");
        }
        assert_eq!(fixture()["health"], "Stale heartbeat");
        assert_eq!(fixture()["mode"], "Local only");
    }
    #[test]
    fn history_does_not_invent_samples() {
        let mut h = History::default();
        let mut v = fixture();
        h.observe(&mut v, 0);
        h.observe(&mut v, 3);
        h.observe(&mut v, 61);
        assert_eq!(v["rows"][0]["trace"], json!([[58, 2], [0, 2]]));
        h.observe(&mut v, 122);
        assert_eq!(v["rows"][0]["trace"], json!([[0, 2]]));
    }
    #[test]
    fn stale_file_filter_preserves_recent_and_uncertain_entries() {
        let modified = Some(UNIX_EPOCH + std::time::Duration::from_secs(100));
        assert!(expired_file(modified, 126.0));
        for now in [90.0, 100.0, 120.0, 125.0] {
            assert!(!expired_file(modified, now));
        }
        assert!(!expired_file(None, 999.0));
    }
    #[test]
    fn reasons_are_bounded_and_redacted() {
        let mut g = json!({"gateway_pid":9,"updated_at":100,"server":"Demo","state":"awake",
            "mode":"connected","awake_reason":"page","next_page_seconds":490,"cursor":"private-fixture"});
        let v = row(&g, 110., |_| true).unwrap();
        assert_eq!(v["page_left"], 480);
        assert_eq!(v["awake_reason"], "page");
        assert!(!v.to_string().contains("private-fixture"));
        g["next_page_seconds"] = json!(86401);
        assert!(row(&g, 110., |_| true).unwrap()["page_left"].is_null());
        g["awake_reason"] = json!("private-fixture");
        let v = row(&g, 110., |_| true).unwrap();
        assert!(v["awake_reason"].is_null());
        assert!(!v.to_string().contains("private-fixture"));
    }
    #[test]
    fn gateway_contract() {
        let mut g = json!({"gateway_pid":9,"updated_at":100,"server":"X","state":"awake","idle_seconds":60,"rss_bytes":1048576,"private_field":"never export"});
        let v = row(&g, 110., |_| true).unwrap();
        assert_eq!(v["mib"], 1.);
        assert_eq!(v["eligible"], true);
        assert!(v.get("private_field").is_none());
        for t in [94., 121.] {
            assert!(row(&g, t, |_| true).is_none())
        }
        assert!(row(&g, 110., |_| false).is_none());
        g["mode"] = json!("connected");
        assert_eq!(row(&g, 110., |_| true).unwrap()["eligible"], false);
        g["state"] = json!("busy");
        g["mode"] = json!("on-demand");
        assert_eq!(row(&g, 110., |_| true).unwrap()["eligible"], false);
    }
}
