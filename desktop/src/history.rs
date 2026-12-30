//! Opt-in anonymous counters for Local Auto. Never serialize a live status object.
use crate::runtime::{read, replace, save, validate, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetSystemTime};

const HEADER: &str = "utc,samples,available_min_mib,cpu_peak_pct,protected_samples,pressure_samples,nap_requests,peak_adjusted,awake,busy,asleep\n";
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub fn enabled(dir: &Path) -> bool {
    read(&dir.join("history.json"))["enabled"] == true
}

pub fn setting(action: &str) -> Result<Value> {
    let dir = crate::controls::config()?;
    match action {
        "on" | "off" => save(&dir.join("history.json"), &json!({"enabled":action=="on"}))?,
        "status" => {}
        _ => return Err("Use history on, off or status.".into()),
    }
    let active = enabled(&dir);
    Ok(json!({"enabled":active,"directory":dir.join("history"),
        "message":if active {"Local Auto will record performance totals."} else {"Performance logging is off."}}))
}

#[derive(Default)]
pub struct Minute {
    pub last: f64,
    pub error: bool,
    count: u64,
    free: Option<u64>,
    cpu: Option<u64>,
    protected: u64,
    pressure: u64,
    naps: u64,
    adjusted: usize,
}

impl Minute {
    pub fn observe(
        &mut self,
        free: u64,
        cpu: Option<u64>,
        protected: bool,
        pressure: bool,
        nap: bool,
        adjusted: usize,
    ) {
        self.count += 1;
        if free > 0 {
            self.free = Some(self.free.unwrap_or(free).min(free));
        }
        self.cpu = self.cpu.max(cpu);
        self.protected += u64::from(protected);
        self.pressure += u64::from(pressure);
        self.naps += u64::from(nap);
        self.adjusted = self.adjusted.max(adjusted);
    }

    fn line(&self, timestamp: &str, snapshot: &Value) -> String {
        let field = |n: Option<u64>| n.map(|v| v.to_string()).unwrap_or_default();
        let count = |state: &str| {
            if snapshot["warning"] == true {
                return String::new();
            }
            snapshot["rows"]
                .as_array()
                .map(|r| r.iter().filter(|v| v["state"] == state).count().to_string())
                .unwrap_or_default()
        };
        format!(
            "{timestamp},{},{},{},{},{},{},{},{},{},{}\n",
            self.count,
            field(self.free),
            field(self.cpu),
            self.protected,
            self.pressure,
            self.naps,
            self.adjusted,
            count("awake"),
            count("busy"),
            count("asleep")
        )
    }

    pub fn flush(&mut self, dir: &Path, clock: f64) {
        if self.count == 0 {
            return;
        }
        let mut d = SYSTEMTIME::default();
        unsafe { GetSystemTime(&mut d) };
        let timestamp = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            d.wYear, d.wMonth, d.wDay, d.wHour, d.wMinute, d.wSecond
        );
        let path = dir
            .join("history")
            .join(format!("{}.csv", DAYS[d.wDayOfWeek as usize]));
        let line = self.line(&timestamp, &crate::state::snapshot());
        let failed = append(&path, &timestamp[..10], &line).is_err();
        *self = Self {
            last: clock,
            error: failed,
            ..Default::default()
        };
    }
}

fn append(path: &Path, date: &str, line: &str) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Error, ErrorKind};
    validate(path).map_err(Error::other)?;
    if path.exists() {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.len() > 512 * 1024 {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut lines = BufReader::new(fs::File::open(path)?).lines();
        if lines.next().transpose()?.as_deref() != Some(HEADER.trim_end()) {
            return Err(ErrorKind::InvalidData.into());
        }
        if lines
            .next()
            .transpose()?
            .is_some_and(|s| s.starts_with(date))
        {
            return fs::OpenOptions::new()
                .append(true)
                .open(path)?
                .write_all(line.as_bytes());
        }
    }
    replace(path, format!("{HEADER}{line}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_aggregate_valid_samples() {
        let mut m = Minute::default();
        m.observe(0, None, false, false, false, 0);
        m.observe(850, Some(16), true, true, true, 3);
        m.observe(950, Some(14), true, false, false, 1);
        let s = json!({"rows":[{"server":"private","state":"asleep","client":"secret"},{"state":"busy"}]});
        assert_eq!(m.line("utc", &s), "utc,3,850,16,2,1,1,3,0,1,1\n");
        assert_eq!(
            m.line("utc", &json!({"warning":true})),
            "utc,3,850,16,2,1,1,3,,,\n"
        );
    }
    #[test]
    fn same_weekday_rotates_and_unrelated_files_are_preserved() {
        let path = std::env::temp_dir().join(format!(
            "SleepyRAM-QA-{}-{}.csv",
            std::process::id(),
            crate::runtime::now().to_bits()
        ));
        append(&path, "2026-12-23", "2026-12-23T12:00:00Z,1\n").unwrap();
        append(&path, "2026-12-23", "2026-12-23T12:01:00Z,1\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 3);
        append(&path, "2026-12-30", "2026-12-30T12:00:00Z,1\n").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{HEADER}2026-12-30T12:00:00Z,1\n")
        );
        fs::write(&path, "unrelated").unwrap();
        assert!(append(&path, "2026-12-31", "x").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "unrelated");
        fs::remove_file(path).unwrap();
    }
}
