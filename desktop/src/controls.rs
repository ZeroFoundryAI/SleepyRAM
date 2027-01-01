use crate::{runtime::*, setup, state};
use serde_json::{json, Value as V};
use std::{env, fs, path::PathBuf, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::Threading::GetSystemTimes,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};
pub fn config() -> Result<PathBuf> {
    Ok(root()?.join("control"))
}
pub fn mode() -> String {
    config()
        .ok()
        .map(|p| {
            read(&p.join("settings.json"))["mode"]
                .as_str()
                .unwrap_or("off")
                .to_owned()
        })
        .unwrap_or_else(|| "off".into())
}
pub fn child(flag: &str) -> Result<()> {
    let exe = env::current_exe().map_err(|_| "No local executable")?;
    // A long-lived child must not hold a caller's redirected stdout/stderr open.
    // Windows can inherit other inheritable handles even with Stdio::null().
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{CreateProcessW, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW},
    };
    if !matches!(flag, "--regulator" | "--widget" | "--dashboard") {
        return Err("Unknown background mode".into());
    }
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut args: Vec<u16> = [b'"' as u16]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain("\" ".encode_utf16())
        .chain(flag.encode_utf16())
        .chain([0])
        .collect();
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: both strings are terminated, command line is writable, and the
    // returned handles belong to this process only when creation succeeds.
    unsafe {
        if CreateProcessW(
            path.as_ptr(),
            args.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_NO_WINDOW,
            std::ptr::null(),
            std::ptr::null(),
            &si,
            &mut pi,
        ) == 0
        {
            return Err("Unable to start background process".into());
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    Ok(())
}
pub fn auto(level: &str) -> Result<V> {
    if !matches!(level, "off" | "local" | "codex") {
        return Err("Invalid mode".into());
    }
    let folder = config()?;
    let path = folder.join("settings.json");
    let old = read(&path);
    let requested = json!({"mode":level});
    save(&path, &requested)?;
    if level != "off" {
        if let Err(e) = child("--regulator") {
            if read(&path) == requested {
                save(
                    &path,
                    &if old.is_object() {
                        old
                    } else {
                        json!({"mode":"off"})
                    },
                )?;
            }
            return Err(e);
        }
    }
    Ok(
        json!({"message":if level!="off"{"Auto requested. Watch the heartbeat for confirmation."}else{"Auto disabled. Waiting for the monitor to stop."}}),
    )
}
#[derive(Default)]
struct Pressure {
    lows: u32,
    active: bool,
    last: f64,
}
impl Pressure {
    fn update(&mut self, mib: u64, limit: u64, now: f64) -> bool {
        if mib >= limit + 512 {
            self.active = false
        }
        if mib > 0 && mib < limit {
            self.lows += 1
        } else {
            self.lows = 0
        }
        if !self.active && self.lows >= 3 && now - self.last >= 300. {
            self.active = true;
            self.last = now;
            return true;
        }
        false
    }
}
pub fn monitor() -> Result<()> {
    let dir = config()?;
    validate(&dir)?;
    fs::create_dir_all(&dir).map_err(|_| "Settings unavailable")?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("auto.lock"))
        .map_err(|_| "Cannot open lock")?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let mut pressure = Pressure::default();
    let mut next = 0.;
    let mut prev = false;
    let pid = std::process::id();
    let policy = root()?.join("policy.json");
    let mut cpu = Cpu::default();
    let mut guard = crate::priority::Guard::default();
    let mut monitor: Option<crate::sensors::Monitor> = None;
    let mut retry = 0.;
    let mut hint = 0.;
    let mut advise_after = 0.;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut tracked = 0;
    let mut last_poll = 0.;
    let mut focus = V::Null;
    let mut pref = mode();
    let mut claims = vec![];
    let mut frame = V::Null;
    let mut use_pct = 0;
    let mut category = "other";
    let mut failed = 0;
    let mut log = crate::history::Minute::default();
    let mut logging = false;
    loop {
        let clock = now();
        // A clock correction must not suspend preference checks or logging.
        let slow = clock < last_poll || clock - last_poll >= 1.;
        if slow {
            pref = mode();
            if !matches!(pref.as_str(), "local" | "codex") {
                if logging && crate::history::enabled(&dir) {
                    log.flush(&dir, clock);
                }
                break;
            }
            focus = read(&dir.join("focus.json"));
            claims = crate::agent::claims();
            last_poll = clock;
        }
        let mut front = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), &mut front);
        }
        if !slow && tracked == front {
            thread::sleep(Duration::from_millis(40));
            continue;
        }
        if front != tracked || slow {
            category = crate::host::category(front)
        }
        if tracked != front {
            monitor = None;
            retry = 0.;
            frame = V::Null
        }
        tracked = front;
        let target = focus["pid"]
            .as_u64()
            .map(|v| v as u32)
            .filter(|id| process_start(*id).is_some_and(|t| focus["start"] == t));
        let active = target == Some(front);
        let game = active && focus["game"] == true || target.is_none() && category == "game";
        let pinned = target.is_some() && focus["pinned"] == true;
        let protected = focus["manual"] == true
            || active
            || pinned
            || game
            || target.is_none() && matches!(category, "creative" | "meeting")
            || hint > clock && pref == "codex";
        if protected != prev || clock >= next {
            if protected {
                set_priority("below_normal", true)?;
            } else if read(&policy)["owner_pid"] == pid {
                set_priority("normal", false)?;
            }
            prev = protected;
            next = clock + 4.;
        }
        let changed = guard.sync(
            &claims,
            front,
            protected,
            if pinned || active {
                target
            } else if game {
                Some(front)
            } else {
                None
            },
        );
        if slow {
            let (free, _) = available();
            let measured = cpu.sample();
            use_pct = measured.unwrap_or(0);
            let requested = pressure.update(free, if game { 4096 } else { 2048 }, clock)
                && nap(60).is_ok();
            logging = pref == "local" && crate::history::enabled(&dir);
            if logging {
                log.observe(free, measured, protected, pressure.active, requested, changed);
                if clock < log.last || clock - log.last >= 60.0 {
                    log.flush(&dir, clock);
                }
            } else {
                log = crate::history::Minute::default();
            }
            if let Ok(true) = rx.try_recv() {
                hint = clock + 60.;
            }
            if pref == "codex" && pressure.active && clock >= advise_after {
                advise_after = clock + 900.;
                let log = dir.join("advice-budget.json");
                let mut times: Vec<f64> = read(&log)
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(V::as_f64)
                    .filter(|v| *v > clock - 86400.)
                    .collect();
                if times.len() >= 6 || times.iter().any(|n| clock - *n < 900.) {
                    continue;
                }
                times.push(clock);
                if save(&log, &json!(times)).is_err() {
                    continue;
                }
                let reply = tx.clone();
                thread::spawn(move || {
                    let _ = reply.send(
                        crate::advisor::ask(use_pct, free, 0, 0, 0)
                            .is_ok_and(|v| v["decision"] == "CONSERVE"),
                    );
                });
            }
            if game && front != 0 {
                if clock >= retry && monitor.is_none() {
                    monitor = crate::sensors::Monitor::open(front);
                    retry = clock + 30.;
                }
                frame = monitor
                    .as_ref()
                    .filter(|m| m.pid == front)
                    .and_then(|m| m.sample())
                    .unwrap_or(V::Null);
            } else {
                monitor = None;
                frame = V::Null
            }
        }
        if let Err(error) = save(
            &dir.join("live.json"),
            &json!({"running":true,"mode":pref,"time":clock,"controller_pid":pid,"protected":protected,"category":if game{"game"}else{category},"adjusted":changed,"frames":frame,"pressure":pressure.active,"cpu":use_pct,"last_nap":pressure.last,
                "version":env!("CARGO_PKG_VERSION"),"logging":logging,"log_error":log.error,"log_time":if logging && !log.error {Some(log.last)} else {None}}),
        ) {
            failed += 1;
            if failed >= 5 {
                return Err(error);
            }
        } else {
            failed = 0
        }
        thread::sleep(Duration::from_millis(40));
    }
    drop(guard);
    if read(&policy)["owner_pid"] == pid {
        set_priority("normal", false)?;
    }
    save(
        &dir.join("live.json"),
        &json!({"running":false,"time":now()}),
    )?;
    Ok(())
}
fn ticks(t: FILETIME) -> u64 {
    t.dwLowDateTime as u64 | ((t.dwHighDateTime as u64) << 32)
}
pub fn process_start(pid: u32) -> Option<u64> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut data = [FILETIME::default(); 4];
        let ok = GetProcessTimes(h, &mut data[0], &mut data[1], &mut data[2], &mut data[3]);
        CloseHandle(h);
        (ok != 0).then(|| ticks(data[0]))
    }
}
fn active() -> Result<V> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    }
    let start = process_start(pid).ok_or("No accessible foreground app")?;
    if pid == std::process::id() {
        return Err("Switch to your target app during the countdown.".into());
    }
    Ok(json!({"pid":pid,"start":start}))
}
pub fn focus(mode: &str) -> Result<V> {
    let mut data = match mode {
        "off" | "follow" | "auto" => json!({}),
        "manual" => json!({"manual":true}),
        "window" | "game" => {
            thread::sleep(Duration::from_secs(5));
            active()?
        }
        s => {
            let id = s
                .trim_start_matches("game-")
                .parse::<u32>()
                .map_err(|_| "Invalid focus PID")?;
            let stamp = process_start(id).ok_or("Unavailable process")?;
            json!({"pid":id,"start":stamp,"pinned":!s.starts_with("game-")})
        }
    };
    data["game"] = json!(mode == "game" || mode.starts_with("game-"));
    save(&config()?.join("focus.json"), &data)?;
    Ok(
        json!({"message":if mode=="off"{"Focus preference cleared."}else{"Focus preference saved. Local Auto must be online to apply it."}}),
    )
}
#[derive(Default)]
pub struct Cpu {
    last: Option<(u64, u64)>,
}
impl Cpu {
    pub fn sample(&mut self) -> Option<u64> {
        let mut t = [FILETIME::default(); 3];
        if unsafe { GetSystemTimes(&mut t[0], &mut t[1], &mut t[2]) } == 0 {
            return None;
        }
        let idle = ticks(t[0]);
        let total = ticks(t[1]) + ticks(t[2]);
        let (i, s) = self.last.replace((idle, total))?;
        let span = total.checked_sub(s)?;
        if span == 0 {
            return None;
        }
        Some(100 * span.saturating_sub(idle.saturating_sub(i)) / span)
    }
}
pub fn launch_view() -> String {
    config()
        .ok()
        .and_then(|dir| {
            read(&dir.join("view.json"))["layout"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "wide".into())
}
pub fn execute(op: &str) -> Result<V> {
    let mut parts = op.split(':');
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("");
    match cmd {
        "view" if matches!(arg, "wide" | "compact" | "widget") => {
            save(&config()?.join("view.json"), &json!({"layout":arg}))?;
            Ok(json!({"message":"Saved. Open SleepyRAM.exe again to use this view."}))
        }
        "scan" => Ok(json!({"servers":setup::list()})),
        "change" => setup::apply(
            arg,
            parts.next().and_then(|s| s.parse().ok()).unwrap_or(600),
            parts.next().unwrap_or(""),
        ),
        "widget" => {
            child("--widget")?;
            Ok(json!({"message":"Widget opened."}))
        }
        "dashboard" => {
            child("--dashboard")?;
            Ok(json!({"message":"Dashboard opened."}))
        }
        "auto" => auto(arg),
        "history" => crate::history::setting(arg),
        "open-history" => {
            let path = config()?.join("history");
            validate(&path)?;
            if !path.is_dir() {
                return Err("Start Local Auto with logging enabled to create the first log.".into());
            }
            let windows = env::var_os("SystemRoot").ok_or("Windows folder unavailable")?;
            std::process::Command::new(PathBuf::from(windows).join("explorer.exe"))
                .arg(path)
                .spawn()
                .map_err(|_| "Could not open the log folder.")?;
            Ok(json!({"message":"Opened the local performance logs."}))
        }
        "focus" => focus(arg),
        "nap" => {
            if !state::snapshot()["rows"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["eligible"] == true))
            {
                return Err("No eligible idle servers.".into());
            }
            nap(60)?;
            Ok(json!({"message":"Nap requested. Check the next server update."}))
        }
        "hold" | "release" => {
            let pid = arg.parse::<u32>().map_err(|_| "Invalid gateway")?;
            let s = state::snapshot();
            let row = s["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == pid && r["state"] != "asleep" && r["connected"] == false)
                .ok_or("Server no longer awake.")?;
            if row["timed"] != true {
                return Err("This gateway has no hold confirmation. Update it first.".into());
            }
            save(
                &root()?.join("orders").join(format!("{pid}.json")),
                &json!({"at":now(),"keep_until":if cmd=="hold"{now()+900.}else{0.},"sleep":false}),
            )?;
            Ok(json!({"message":"Request sent. The server row will show an acknowledged hold."}))
        }
        _ => Err("Unknown operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hysteresis() {
        let mut p = Pressure::default();
        for i in 0..2 {
            assert!(!p.update(1500, 2048, 1000. + i as f64))
        }
        assert!(p.update(1500, 2048, 1002.));
        assert!(!p.update(1500, 2048, 1440.));
        assert!(!p.update(2500, 2048, 1500.));
        assert!(p.active);
        assert!(!p.update(2600, 2048, 1501.));
        assert!(!p.active)
    }
}
