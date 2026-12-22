//! Optional read-only NVIDIA and Intel service clients. No DLL is redistributed.
use libloading::Library;
use serde_json::{json, Value as V};
use std::{collections::HashSet, ffi::c_void, path::PathBuf, sync::OnceLock};
type Handle = *mut c_void;
struct Device {
    lib: Library,
    dev: usize,
}
fn driver() -> Option<&'static Device> {
    static GPU: OnceLock<Option<Device>> = OnceLock::new();
    GPU.get_or_init(|| unsafe {
        let path = PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/nvml.dll");
        let lib = Library::new(path).ok()?;
        let mut dev = std::ptr::null_mut();
        if lib
            .get::<unsafe extern "C" fn() -> i32>(b"nvmlInit_v2")
            .ok()?()
            != 0
        {
            return None;
        }
        if lib
            .get::<unsafe extern "C" fn(u32, *mut Handle) -> i32>(b"nvmlDeviceGetHandleByIndex_v2")
            .ok()?(0, &mut dev)
            != 0
            || dev.is_null()
        {
            return None;
        }
        Some(Device {
            lib,
            dev: dev as usize,
        })
    })
    .as_ref()
}
pub fn nvml() -> Option<V> {
    let d = driver()?;
    let dev = d.dev as Handle;
    let mut mem = [0u64; 3];
    let mut util = [0u32; 2];
    let mut temp = 0;
    unsafe {
        if d.lib
            .get::<unsafe extern "C" fn(Handle, *mut u64) -> i32>(b"nvmlDeviceGetMemoryInfo")
            .ok()?(dev, mem.as_mut_ptr())
            != 0
            || d.lib
                .get::<unsafe extern "C" fn(Handle, *mut u32) -> i32>(
                    b"nvmlDeviceGetUtilizationRates",
                )
                .ok()?(dev, util.as_mut_ptr())
                != 0
            || d.lib
                .get::<unsafe extern "C" fn(Handle, u32, *mut u32) -> i32>(
                    b"nvmlDeviceGetTemperature",
                )
                .ok()?(dev, 0, &mut temp)
                != 0
        {
            return None;
        }
    }
    (mem[0] > 0 && mem[1] <= mem[0] && util[0] <= 100 && (1..150).contains(&temp))
        .then(|| json!({"busy":util[0],"free":mem[1]>>20,"total":mem[0]>>20,"temp":temp}))
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Process {
    pid: u32,
    used: u64,
    instance: u32,
    compute: u32,
}
pub fn per_process(own: &HashSet<u32>) -> Option<V> {
    let d = driver()?;
    let mut out = json!({});
    for sym in [
        "nvmlDeviceGetComputeRunningProcesses_v3",
        "nvmlDeviceGetGraphicsRunningProcesses_v3",
    ] {
        let mut rows = [Process::default(); 512];
        let mut n = 512;
        unsafe {
            if d.lib
                .get::<unsafe extern "C" fn(Handle, *mut u32, *mut Process) -> i32>(sym.as_bytes())
                .ok()?(d.dev as Handle, &mut n, rows.as_mut_ptr())
                != 0
            {
                return None;
            }
        }
        for p in rows.iter().take(n as usize) {
            if own.contains(&p.pid) && p.used != u64::MAX {
                out[p.pid.to_string()] = json!(p.used >> 20)
            }
        }
    }
    Some(out)
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Field {
    metric: u32,
    stat: u32,
    device: u32,
    index: u32,
    offset: u64,
    size: u64,
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Frame {
    chain: u64,
    ms: f64,
}
pub struct Monitor {
    lib: Library,
    session: Handle,
    query: Handle,
    pub pid: u32,
    tracking: bool,
}
impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            if !self.query.is_null() {
                if let Ok(f) = self
                    .lib
                    .get::<unsafe extern "C" fn(Handle) -> i32>(b"pmFreeFrameQuery")
                {
                    f(self.query);
                }
            }
            if self.tracking {
                if let Ok(f) = self
                    .lib
                    .get::<unsafe extern "C" fn(Handle, u32) -> i32>(b"pmStopTrackingProcess")
                {
                    f(self.session, self.pid);
                }
            }
            if !self.session.is_null() {
                if let Ok(f) = self
                    .lib
                    .get::<unsafe extern "C" fn(Handle) -> i32>(b"pmCloseSession")
                {
                    f(self.session);
                }
            }
        }
    }
}
impl Monitor {
    pub fn open(pid: u32) -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("ProgramFiles")?)
            .join("Intel/PresentMonSharedService/PresentMonAPI2.dll");
        unsafe {
            let lib = Library::new(path).ok()?;
            let mut ver = [0u16; 128];
            if lib
                .get::<unsafe extern "C" fn(*mut u16) -> i32>(b"pmGetApiVersion")
                .ok()?(ver.as_mut_ptr())
                != 0
                || ver[..2] != [3, 3]
            {
                return None;
            }
            let mut mon = Self {
                lib,
                session: std::ptr::null_mut(),
                query: std::ptr::null_mut(),
                pid,
                tracking: false,
            };
            if mon
                .lib
                .get::<unsafe extern "C" fn(*mut Handle) -> i32>(b"pmOpenSession")
                .ok()?(&mut mon.session)
                != 0
            {
                return None;
            }
            if mon
                .lib
                .get::<unsafe extern "C" fn(Handle, u32) -> i32>(b"pmStartTrackingProcess")
                .ok()?(mon.session, pid)
                != 0
            {
                return None;
            }
            mon.tracking = true;
            let mut fields = [
                Field {
                    metric: 1,
                    ..Default::default()
                },
                Field {
                    metric: 17,
                    ..Default::default()
                },
            ];
            let mut size = 0u32;
            if mon
                .lib
                .get::<unsafe extern "C" fn(Handle, *mut Handle, *mut Field, u64, *mut u32) -> i32>(
                    b"pmRegisterFrameQuery",
                )
                .ok()?(
                mon.session,
                &mut mon.query,
                fields.as_mut_ptr(),
                2,
                &mut size,
            ) != 0
                || size != 16
                || fields[0].offset != 0
                || fields[1].offset != 8
                || fields.iter().any(|f| f.size != 8)
            {
                return None;
            }
            Some(mon)
        }
    }
    pub fn sample(&self) -> Option<V> {
        let mut frames = [Frame::default(); 1024];
        let mut n = 1024;
        unsafe {
            if self
                .lib
                .get::<unsafe extern "C" fn(Handle, u32, *mut Frame, *mut u32) -> i32>(
                    b"pmConsumeFrames",
                )
                .ok()?(self.query, self.pid, frames.as_mut_ptr(), &mut n)
                != 0
                || n == 0
                || n >= 1024
            {
                return None;
            }
        }
        let rows = &frames[..n as usize];
        if rows.iter().any(|f| f.chain != rows[0].chain) {
            return None;
        }
        let mut times: Vec<_> = rows
            .iter()
            .filter(|f| f.ms > 0. && f.ms < 60000.)
            .map(|f| f.ms)
            .collect();
        if times.is_empty() {
            return None;
        }
        times.sort_by(f64::total_cmp);
        let fps = 1000. * times.len() as f64 / times.iter().sum::<f64>();
        Some(
            json!({"fps":fps.round(),"p99":times[(times.len()*99).div_ceil(100)-1],"frames":times.len()}),
        )
    }
}
fn net() -> Option<u64> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let mut table = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let bytes = rows
            .iter()
            .filter(|r| r.Type != 24 && r.OperStatus == 1)
            .fold(0u64, |a, r| {
                a.saturating_add(r.InOctets).saturating_add(r.OutOctets)
            });
        FreeMibTable(table.cast());
        Some(bytes)
    }
}
pub fn rates() -> V {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Performance::*;
    let mut result = json!({});
    unsafe {
        let mut q = null_mut();
        if PdhOpenQueryW(null(), 0, &mut q) != 0 {
            return result;
        }
        let mut counters = vec![];
        for (key, name) in [
            ("read", r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            ("write", r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            ("busy", r"\PhysicalDisk(_Total)\% Disk Time"),
        ] {
            let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
            let mut counter = null_mut();
            if PdhAddEnglishCounterW(q, name.as_ptr(), 0, &mut counter) == 0 {
                counters.push((key, counter))
            }
        }
        PdhCollectQueryData(q);
        let start = std::time::Instant::now();
        let first = net();
        std::thread::sleep(std::time::Duration::from_millis(450));
        if let Some((a, b)) = first.zip(net()) {
            result["network"] =
                json!(b.saturating_sub(a) as f64 / start.elapsed().as_secs_f64() / 1048576.);
        }
        PdhCollectQueryData(q);
        for (key, counter) in counters {
            let mut val = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut val) == 0
                && val.CStatus <= 1
            {
                result[key] =
                    json!(val.Anonymous.doubleValue / if key == "busy" { 1. } else { 1048576. });
            }
        }
        PdhCloseQuery(q);
    }
    result
}
