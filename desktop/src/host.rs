//! Windows process identities, local metrics and optional integrations.
use crate::{controls::process_start, runtime::*};
use serde_json::{json, Value as V};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    os::windows::fs::MetadataExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::*},
};
pub fn processes() -> HashMap<u32, (u32, String)> {
    let mut out = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut ent = PROCESSENTRY32W::default();
        ent.dwSize = std::mem::size_of_val(&ent) as u32;
        let mut ok = Process32FirstW(snap, &mut ent);
        while ok != 0 {
            let end = ent
                .szExeFile
                .iter()
                .position(|n| *n == 0)
                .unwrap_or(ent.szExeFile.len());
            out.insert(
                ent.th32ProcessID,
                (
                    ent.th32ParentProcessID,
                    String::from_utf16_lossy(&ent.szExeFile[..end]).to_lowercase(),
                ),
            );
            ok = Process32NextW(snap, &mut ent)
        }
        CloseHandle(snap);
    }
    out
}
fn parent(map: &HashMap<u32, (u32, String)>) -> Option<u32> {
    let mut pid = std::process::id();
    for _ in 0..5 {
        let next = map.get(&pid)?.0;
        if process_start(next)? > process_start(pid)? {
            return None;
        }
        let n = map.get(&next)?.1.as_str();
        if matches!(
            n,
            "explorer.exe" | "services.exe" | "system" | "wininit.exe" | "svchost.exe"
        ) {
            return None;
        }
        if !(matches!(n, "cmd.exe" | "conhost.exe" | "python.exe" | "pythonw.exe")
            || n.starts_with("sleepyram"))
        {
            return Some(next);
        }
        pid = next
    }
    None
}
pub fn parent_agent() -> Option<u32> {
    parent(&processes())
}
pub fn family() -> HashSet<u32> {
    let map = processes();
    let Some(pid) = parent(&map) else {
        return HashSet::new();
    };
    let mut own = HashSet::from([pid]);
    loop {
        let count = own.len();
        for (&child, (par, _)) in &map {
            if own.contains(par)
                && !own.contains(&child)
                && process_start(child)
                    .zip(process_start(*par))
                    .is_some_and(|(a, b)| a >= b)
            {
                own.insert(child);
            }
        }
        if own.len() == count {
            break;
        }
    }
    own
}
pub fn inspect() -> V {
    let mut rows = vec![];
    for (id, (_, name)) in processes() {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, id);
            if h.is_null() {
                continue;
            }
            let mut mem = PROCESS_MEMORY_COUNTERS::default();
            if K32GetProcessMemoryInfo(h, &mut mem, std::mem::size_of_val(&mem) as u32) != 0 {
                rows.push((mem.WorkingSetSize >> 20, id, name));
            }
            CloseHandle(h);
        }
    }
    rows.sort_unstable_by(|a, b| b.cmp(a));
    json!(rows)
}
pub fn audit(p: &Path) -> V {
    let mut todo = vec![p.to_owned()];
    let (mut folders, mut singles, mut skip, mut count) = (0, 0, 0, 0);
    'outer: while let Some(folder) = todo.pop() {
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.file_attributes() & 0x400 == 0) {
            skip += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            skip += 1;
            continue;
        };
        let mut one = false;
        let mut n = 0;
        for entry in entries.flatten() {
            count += 1;
            if count > 10000 {
                break 'outer;
            }
            n += 1;
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if matches!(
                    name.as_str(),
                    ".git" | "node_modules" | ".venv" | "__pycache__"
                ) {
                    skip += 1
                } else {
                    todo.push(entry.path())
                }
            } else if name.ends_with(".json") && entry.file_type().is_ok_and(|t| t.is_file()) {
                one = true
            }
        }
        folders += 1;
        if one && n == 1 {
            singles += 1
        }
    }
    json!({"message":format!("{folders} folders · {singles} with one JSON file · {skip} skipped · {}",if count>10000{"stopped at 10,000 entries"}else{"complete"})})
}
fn nvidia(query: &str) -> Option<String> {
    let bin = std::path::PathBuf::from(env::var_os("SystemRoot")?).join("System32/nvidia-smi.exe");
    if !bin.is_file() {
        return None;
    }
    let mut c = background(&bin)
        .args([query, "--format=csv,noheader,nounits", "-i", "0"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let t = Instant::now();
    loop {
        if let Some(status) = c.try_wait().ok()? {
            if !status.success() {
                return None;
            }
            break;
        }
        if t.elapsed().as_secs() >= 3 {
            let _ = c.kill();
            let _ = c.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(10))
    }
    String::from_utf8(c.wait_with_output().ok()?.stdout).ok()
}
pub fn card() -> Option<V> {
    if let Some(data) = crate::sensors::nvml() {
        return Some(data);
    }
    let line = nvidia("--query-gpu=utilization.gpu,memory.free,memory.total,temperature.gpu")?;
    let mut p = line
        .lines()
        .next()?
        .split(',')
        .map(|n| n.trim().parse::<u64>().ok());
    let (busy, free, total, temp) = (p.next()??, p.next()??, p.next()??, p.next()??);
    (busy <= 100 && free <= total && total > 0 && (1..150).contains(&temp))
        .then(|| json!({"busy":busy,"free":free,"total":total,"temp":temp}))
}
pub fn vram(own: &HashSet<u32>) -> V {
    if let Some(v) = crate::sensors::per_process(own) {
        return v;
    }
    let mut data = json!({});
    if let Some(src) = nvidia("--query-compute-apps=pid,used_memory") {
        for line in src.lines() {
            if let Some((a, b)) = line.split_once(',') {
                if let (Ok(pid), Ok(m)) = (a.trim().parse::<u32>(), b.trim().parse::<u64>()) {
                    if own.contains(&pid) {
                        data[pid.to_string()] = json!(m)
                    }
                }
            }
        }
    }
    data
}
fn request(port: u16, path: &str, body: Option<V>) -> Option<V> {
    let timeout = Duration::from_secs(3);
    let mut stream =
        TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let verb = if body.is_some() { "POST" } else { "GET" };
    let data = body.map(|b| b.to_string()).unwrap_or_default();
    write!(stream,"{verb} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).ok()?;
    let mut buf = String::new();
    stream.take(1048576).read_to_string(&mut buf).ok()?;
    let (headers, rest) = buf.split_once("\r\n\r\n")?;
    if !headers
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .starts_with('2')
    {
        return None;
    }
    if rest.trim().is_empty() {
        Some(V::Null)
    } else {
        serde_json::from_str(rest).ok()
    }
}
pub fn unload() -> V {
    let before = card();
    let mut asked = vec![];
    if let Some(doc) = request(11434, "/api/ps", None) {
        for m in doc["models"].as_array().into_iter().flatten() {
            if m["size_vram"].as_u64().unwrap_or(0) > 0
                && m["name"].is_string()
                && request(
                    11434,
                    "/api/generate",
                    Some(json!({"model":m["name"],"keep_alive":0})),
                )
                .is_some()
            {
                asked.push("Ollama")
            }
        }
    }
    if request(
        8188,
        "/free",
        Some(json!({"unload_models":true,"free_memory":true})),
    )
    .is_some()
    {
        asked.push("ComfyUI")
    }
    if !asked.is_empty() {
        thread::sleep(Duration::from_millis(1500))
    }
    let after = card();
    json!({"asked":asked,"free_before_mib":before.map(|v|v["free"].clone()),"free_after_mib":after.map(|v|v["free"].clone())})
}
pub fn category(pid: u32) -> &'static str {
    let mut buf = [0u16; 4096];
    let mut len = buf.len() as u32;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return "other";
        }
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return "other";
        }
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
    if [
        "\\steamapps\\common\\",
        "\\epic games\\",
        "\\xboxgames\\",
        "\\riot games\\",
        "\\gog galaxy\\games\\",
    ]
    .iter()
    .any(|s| path.contains(s))
    {
        return "game";
    }
    match path.rsplit('\\').next().unwrap_or("") {
        "blender.exe" | "afterfx.exe" | "photoshop.exe" | "premiere pro.exe" | "resolve.exe"
        | "audacity.exe" | "obs64.exe" | "capcut.exe" => "creative",
        "code.exe"
        | "cursor.exe"
        | "devenv.exe"
        | "windowsterminal.exe"
        | "pycharm64.exe"
        | "powershell.exe"
        | "pwsh.exe" => "development",
        "codex.exe" | "chatgpt.exe" | "claude.exe" | "ollama.exe" => "assistant",
        "chrome.exe" | "firefox.exe" | "brave.exe" | "msedge.exe" => "browser",
        "zoom.exe" | "ms-teams.exe" | "teams.exe" | "discord.exe" => "meeting",
        "fortniteclient-win64-shipping.exe"
        | "cs2.exe"
        | "eldenring.exe"
        | "minecraft.windows.exe"
        | "overwatch.exe" => "game",
        _ => "other",
    }
}
