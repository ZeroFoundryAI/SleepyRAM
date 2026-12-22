//! Restore only values that still match our own changes, on the original process handle.
use crate::{controls::process_start, host};
use serde_json::Value;
use std::collections::HashMap;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::Threading::*,
};
#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTGetProcessSchedulingPriorityClass(process: HANDLE, priority: *mut i32) -> i32;
    fn D3DKMTSetProcessSchedulingPriorityClass(process: HANDLE, priority: i32) -> i32;
}
struct Saved {
    h: HANDLE,
    cpu: u32,
    new_cpu: u32,
    gpu: i32,
    new_gpu: i32,
}
impl Drop for Saved {
    fn drop(&mut self) {
        unsafe {
            if GetPriorityClass(self.h) == self.new_cpu {
                SetPriorityClass(self.h, self.cpu);
            }
            let mut now = 0;
            if self.gpu >= 0
                && D3DKMTGetProcessSchedulingPriorityClass(self.h, &mut now) == 0
                && now == self.new_gpu
            {
                D3DKMTSetProcessSchedulingPriorityClass(self.h, self.gpu);
            }
            CloseHandle(self.h);
        }
    }
}
#[derive(Default)]
pub struct Guard {
    saved: HashMap<(u32, u64), Saved>,
}
impl Guard {
    pub fn sync(
        &mut self,
        claims: &[Value],
        front: u32,
        game: bool,
        selected: Option<u32>,
    ) -> usize {
        let all = host::processes();
        let mut wanted = HashMap::new();
        for row in claims {
            for t in row["targets"].as_array().into_iter().flatten() {
                if let (Some(id), Some(start)) = (t[0].as_u64(), t[1].as_u64()) {
                    wanted.insert((id as u32, start), true);
                }
            }
        }
        if let Some(id) = selected {
            if let Some(start) = process_start(id) {
                wanted.insert((id, start), true);
            }
        }
        if game {
            for (&id, (_, name)) in &all {
                if id != front
                    && matches!(
                        name.as_str(),
                        "ffmpeg.exe"
                            | "blender.exe"
                            | "rustc.exe"
                            | "cl.exe"
                            | "clang.exe"
                            | "handbrakecli.exe"
                            | "ollama.exe"
                            | "llama-server.exe"
                            | "x264.exe"
                            | "x265.exe"
                            | "nvcc.exe"
                    )
                {
                    if let Some(start) = process_start(id) {
                        wanted.entry((id, start)).or_insert(false);
                    }
                }
            }
        }
        self.saved.retain(|k, s| {
            wanted
                .get(k)
                .is_some_and(|v| *v == (s.new_cpu == ABOVE_NORMAL_PRIORITY_CLASS))
                && process_start(k.0) == Some(k.1)
        });
        for (key, boost) in wanted {
            let pid = key.0;
            if self.saved.contains_key(&key) || pid <= 4 || pid == std::process::id() {
                continue;
            }
            let Some((_, name)) = all.get(&pid) else {
                continue;
            };
            if matches!(
                name.as_str(),
                "explorer.exe"
                    | "system"
                    | "winlogon.exe"
                    | "csrss.exe"
                    | "services.exe"
                    | "lsass.exe"
                    | "svchost.exe"
                    | "dwm.exe"
                    | "smss.exe"
                    | "wininit.exe"
            ) {
                continue;
            }
            unsafe {
                let h = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
                    0,
                    pid,
                );
                if h.is_null() {
                    continue;
                }
                let cpu = GetPriorityClass(h);
                if process_start(pid) != Some(key.1) || cpu != NORMAL_PRIORITY_CLASS {
                    CloseHandle(h);
                    continue;
                }
                let new_cpu = if boost {
                    ABOVE_NORMAL_PRIORITY_CLASS
                } else {
                    BELOW_NORMAL_PRIORITY_CLASS
                };
                if SetPriorityClass(h, new_cpu) == 0 {
                    CloseHandle(h);
                    continue;
                }
                let mut gpu = -1;
                let new_gpu = if boost { 3 } else { 1 };
                if D3DKMTGetProcessSchedulingPriorityClass(h, &mut gpu) != 0
                    || gpu != 2
                    || D3DKMTSetProcessSchedulingPriorityClass(h, new_gpu) != 0
                {
                    gpu = -1
                }
                self.saved.insert(
                    key,
                    Saved {
                        h,
                        cpu,
                        new_cpu,
                        gpu,
                        new_gpu,
                    },
                );
            }
        }
        self.saved.len()
    }
}
