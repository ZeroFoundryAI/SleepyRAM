//! Shared Windows process and file primitives. The gateway never loads a WebView.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{JobObjects::*, ProcessStatus::*, SystemInformation::*, Threading::*},
};
pub type Result<T> = std::result::Result<T, String>;
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
pub fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn root() -> Result<PathBuf> {
    let local = crate::state::local();
    let base = match env::var_os("SLEEPY_RAM_HOME").filter(|x| !x.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => {
            let legacy = local.join("PCGuvnah/sleepy");
            let current = local.join("SleepyRAM");
            if legacy.is_dir() && !current.exists() {
                legacy
            } else {
                current
            }
        }
    };
    validate(&base)?;
    Ok(base)
}
pub fn validate(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Invalid state path".into());
    }
    let nearest = path
        .ancestors()
        .find(|p| p.exists())
        .ok_or("Missing profile")?;
    let real = nearest
        .canonicalize()
        .map_err(|_| "Unusable state directory")?;
    if !["USERPROFILE", "TEMP", "LOCALAPPDATA"]
        .iter()
        .filter_map(env::var_os)
        .filter_map(|p| fs::canonicalize(p).ok())
        .any(|p| real.starts_with(p))
    {
        return Err("Choose a private state directory inside your profile.".into());
    }
    if path.ancestors().any(|p| p.is_symlink()) {
        return Err("Linked state paths are not supported".into());
    }
    Ok(())
}
pub fn read(path: &Path) -> Value {
    if path.is_symlink() || !path.metadata().is_ok_and(|m| m.len() <= 32 * 1024 * 1024) {
        return Value::Null;
    }
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(
        ".sleepyram-{}-{}-{}.tmp",
        std::process::id(),
        now().to_bits(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let write = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = write.and_then(|_| {
        for delay in [2, 4, 8, 16, 32] {
            match fs::rename(&temp, path) {
                Err(e)
                    if e.kind() == io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(32 | 33)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay))
                }
                other => return other,
            }
        }
        fs::rename(&temp, path)
    });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn save(path: &Path, data: &Value) -> Result<()> {
    validate(path)?;
    replace(
        path,
        &serde_json::to_vec(data).map_err(|_| "Invalid record")?,
    )
    .map_err(|_| "Unable to save settings. Check permissions.".into())
}
pub fn nap(seconds: u64) -> Result<Value> {
    let v = json!({"requested_at":now(),"reason":"SleepyRAM","min_idle_seconds":seconds.clamp(60,86400),"by_pid":std::process::id()});
    save(&root()?.join("nap.json"), &v)?;
    Ok(v)
}
pub fn available() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX::default();
    m.dwLength = std::mem::size_of_val(&m) as u32;
    unsafe {
        GlobalMemoryStatusEx(&mut m);
    }
    (m.ullAvailPhys >> 20, m.ullTotalPhys >> 20)
}
pub fn policy_value(p: &Value) -> &'static str {
    if p.get("expires_at").is_some()
        && !p["expires_at"]
            .as_f64()
            .is_some_and(|x| x > now() && x <= now() + 3600.)
    {
        return "normal";
    }
    if !p["owner_pid"].is_null()
        && !p["owner_pid"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .is_some_and(crate::state::alive)
    {
        return "normal";
    }
    match p["priority"].as_str() {
        Some("below_normal") => "below_normal",
        Some("idle") => "idle",
        _ => "normal",
    }
}
pub fn set_priority(level: &str, owner: bool) -> Result<()> {
    if !matches!(level, "normal" | "idle" | "below_normal") {
        return Err("Unknown priority".into());
    }
    let mut data = json!({"priority":level,"set_at":now(),"by_pid":std::process::id()});
    if owner {
        data["owner_pid"] = json!(std::process::id());
        data["expires_at"] = json!(now() + 10.)
    }
    save(&root()?.join("policy.json"), &data)
}
pub fn background(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}
pub fn executable(name: &str) -> PathBuf {
    let path = Path::new(name);
    if path.components().count() > 1 || path.extension().is_some() {
        return path.to_owned();
    }
    for folder in
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute())
    {
        for ext in ["exe", "com", "cmd", "bat"] {
            let p = folder.join(name).with_extension(ext);
            if p.is_file() {
                return p;
            }
        }
    }
    path.to_owned()
}
// A job owns only the process we created and its descendants, including npx/uvx launchers.
pub struct Tree {
    pub child: Child,
    job: HANDLE,
}
impl Tree {
    pub fn start(argv: &[String]) -> Result<Self> {
        let mut command = Command::new(executable(&argv[0]));
        command.args(&argv[1..]).stderr(Stdio::inherit());
        Self::launch(command)
    }
    // The pool supplies a fixed executable, a clean environment and a private cwd.
    pub(super) fn launch(mut command: Command) -> Result<Self> {
        command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err("Could not create a Windows job".into());
            }
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const std::ffi::c_void,
                std::mem::size_of_val(&limits) as u32,
            ) == 0
            {
                CloseHandle(job);
                return Err("Could not protect the process tree".into());
            }
            let mut child = command.spawn().map_err(|e| {
                CloseHandle(job);
                format!("Could not start server ({:?})", e.kind())
            })?;
            if AssignProcessToJobObject(job, child.as_raw_handle()) == 0 {
                let _ = child.kill();
                let _ = child.wait();
                CloseHandle(job);
                return Err("Could not attach server to its Windows job".into());
            }
            Ok(Self { child, job })
        }
    }
    // Query only at the point of a proposed nap. We discard the OS tables
    // immediately and never publish network addresses, ports or process IDs.
    pub fn has_live_tcp(&self) -> Option<bool> {
        use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
        let mut storage = [0usize; 1026];
        // SAFETY: storage is aligned for the job header and pointer-sized PIDs.
        // Use the bytes returned by Windows, not the nominal one-element array.
        let ok = unsafe {
            QueryInformationJobObject(
                self.job,
                JobObjectBasicProcessIdList,
                storage.as_mut_ptr().cast(),
                std::mem::size_of_val(&storage) as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        // SAFETY: the call succeeded and storage includes the complete header.
        let header = unsafe { &*storage.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
        let count = header.NumberOfProcessIdsInList as usize;
        let first = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList)
            / std::mem::size_of::<usize>();
        let members = storage.get(first..first.checked_add(count)?)?;
        if members.is_empty() {
            return None;
        }
        Some(live_tcp(AF_INET, members)? || live_tcp(AF_INET6, members)?)
    }
    pub fn measure(&self, level: &str) -> (u64, bool) {
        let target = match level {
            "idle" => IDLE_PRIORITY_CLASS,
            "below_normal" => BELOW_NORMAL_PRIORITY_CLASS,
            _ => NORMAL_PRIORITY_CLASS,
        };
        let mut bytes = 0;
        let mut ok = true;
        unsafe {
            let mut buffer = [0usize; 1026];
            if QueryInformationJobObject(
                self.job,
                JobObjectBasicProcessIdList,
                buffer.as_mut_ptr().cast(),
                std::mem::size_of_val(&buffer) as u32,
                std::ptr::null_mut(),
            ) == 0
            {
                return (0, false);
            }
            let list = &*(buffer.as_ptr() as *const JOBOBJECT_BASIC_PROCESS_ID_LIST);
            let pids = std::slice::from_raw_parts(
                list.ProcessIdList.as_ptr(),
                list.NumberOfProcessIdsInList as usize,
            );
            for pid in pids {
                let h = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION | PROCESS_VM_READ,
                    0,
                    *pid as u32,
                );
                if h.is_null() {
                    ok = false;
                    continue;
                }
                let mut member = 0;
                if IsProcessInJob(h, self.job, &mut member) != 0 && member != 0 {
                    let mut mem = PROCESS_MEMORY_COUNTERS::default();
                    if K32GetProcessMemoryInfo(
                        h,
                        &mut mem,
                        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    ) != 0
                    {
                        bytes += mem.WorkingSetSize as u64
                    }
                    if GetPriorityClass(h) != target {
                        SetPriorityClass(h, target);
                    }
                    ok &= GetPriorityClass(h) == target;
                } else {
                    ok = false
                }
                CloseHandle(h);
            }
            (bytes, ok && !pids.is_empty())
        }
    }
}
// Use the ABI layout for both families. The socket row fields are aligned
// DWORDs; only the owning PID and connection state are ever inspected.
fn live_tcp(family: u16, members: &[usize]) -> Option<bool> {
    use std::mem::{offset_of, size_of};
    use windows_sys::Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER, NetworkManagement::IpHelper::*,
        Networking::WinSock::AF_INET,
    };
    let (start, stride, owner, state) = if family == AF_INET {
        (
            offset_of!(MIB_TCPTABLE_OWNER_PID, table),
            size_of::<MIB_TCPROW_OWNER_PID>(),
            offset_of!(MIB_TCPROW_OWNER_PID, dwOwningPid),
            offset_of!(MIB_TCPROW_OWNER_PID, dwState),
        )
    } else {
        (
            offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
            size_of::<MIB_TCP6ROW_OWNER_PID>(),
            offset_of!(MIB_TCP6ROW_OWNER_PID, dwOwningPid),
            offset_of!(MIB_TCP6ROW_OWNER_PID, dwState),
        )
    };
    let mut data = vec![0u32; 1024];
    for _ in 0..4 {
        let mut bytes = (data.len() * 4) as u32;
        // SAFETY: the buffer is writable for the supplied length and DWORD-aligned.
        let status = unsafe {
            GetExtendedTcpTable(
                data.as_mut_ptr().cast(),
                &mut bytes,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER && bytes <= 16 * 1024 * 1024 {
            data.resize((bytes as usize).div_ceil(4), 0);
            continue;
        }
        if status != 0 {
            return None;
        }
        let end = start.checked_add(stride.checked_mul(data[0] as usize)?)?;
        if end > bytes as usize {
            return None;
        }
        let rows = data.get(start / 4..end / 4)?;
        return Some(rows.chunks_exact(stride / 4).any(|row| {
            members.contains(&(row[owner / 4] as usize))
                && matches!(
                    row[state / 4] as i32,
                    MIB_TCP_STATE_LISTEN
                        | MIB_TCP_STATE_SYN_SENT
                        | MIB_TCP_STATE_SYN_RCVD
                        | MIB_TCP_STATE_ESTAB
                )
        }));
    }
    None
}
impl Drop for Tree {
    fn drop(&mut self) {
        self.child.stdin.take();
        unsafe {
            CloseHandle(self.job);
        }
        let _ = self.child.wait();
    }
}
