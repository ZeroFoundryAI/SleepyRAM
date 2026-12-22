//! Trusted, explicitly reviewed job plans. No shell or global environment changes.
use crate::{controls::Cpu, runtime::*};
use serde_json::{json, Value as V};
use std::{
    collections::VecDeque,
    fs,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, NORMAL_PRIORITY_CLASS,
};
static ACTIVE: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: Mutex<String> = Mutex::new(String::new());
static REVIEW: Mutex<Option<(String, String)>> = Mutex::new(None);
pub fn status() -> V {
    json!({"active":ACTIVE.load(Ordering::Acquire),"text":STATUS.lock().unwrap().as_str()})
}
fn note(x: &str) {
    *STATUS.lock().unwrap() = x.into()
}
struct Job {
    n: usize,
    argv: Vec<String>,
    threads: u64,
    ram: u64,
    vram: u64,
    exclusive: bool,
    front: bool,
    category: String,
    peak: u64,
}
fn parse(src: &str) -> Result<VecDeque<Job>> {
    if src.len() > 262144 {
        return Err("Choose a plan under 256 KiB".into());
    }
    let doc: V = serde_json::from_str(src.trim_start_matches('\u{feff}'))
        .map_err(|_| "Expected a JSON job list")?;
    let list = doc
        .as_array()
        .filter(|x| (1..=128).contains(&x.len()))
        .ok_or("Choose 1 to 128 jobs")?;
    let mut jobs = Vec::new();
    for (n, item) in list.iter().enumerate() {
        if !item.as_object().is_some_and(|o| {
            o.keys().all(|k| {
                matches!(
                    k.as_str(),
                    "argv"
                        | "ram"
                        | "threads"
                        | "vram"
                        | "foreground"
                        | "exclusive_gpu"
                        | "category"
                )
            })
        }) {
            return Err(format!("Job {n} has unsupported fields"));
        }
        let argv = item["argv"]
            .as_array()
            .ok_or("Missing argv array")?
            .iter()
            .map(|a| {
                a.as_str()
                    .filter(|s| {
                        !s.chars()
                            .any(|c| c.is_control() || ('\u{202a}'..='\u{202e}').contains(&c))
                    })
                    .map(String::from)
                    .ok_or("Invalid argument")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let exe = Path::new(argv.first().ok_or("Missing executable")?);
        if !exe.is_absolute()
            || !argv[0].as_bytes().get(1).is_some_and(|c| *c == b':')
            || !exe
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            || !exe.is_file()
        {
            return Err(format!(
                "Job {n} needs an absolute local path to an existing .exe"
            ));
        }
        let number = |k: &str, d: u64| {
            item.get(k)
                .map_or(Some(d), V::as_u64)
                .filter(|n| *n <= 16777216)
                .ok_or("Invalid job size")
        };
        let flag = |k: &str| {
            item.get(k)
                .map_or(Some(false), V::as_bool)
                .ok_or("Invalid job flag")
        };
        let j = Job {
            n,
            category: match item["category"].as_str() {
                Some(s @ ("index" | "render" | "compile" | "inference")) => s.to_string(),
                _ => "other".into(),
            },
            peak: 0,
            argv,
            threads: number("threads", 1)?,
            ram: number("ram", 256)?,
            vram: number("vram", 0)?,
            exclusive: flag("exclusive_gpu")?,
            front: flag("foreground")?,
        };
        if j.threads == 0 || j.ram == 0 || j.exclusive && j.vram == 0 {
            return Err(format!("Invalid budget for job {n}"));
        }
        jobs.push(j)
    }
    jobs.sort_by_key(|j| !j.front);
    Ok(jobs.into())
}
fn gpu() -> Option<(u64, u64, u64)> {
    let g = crate::host::card()?;
    Some((
        g["free"].as_u64()?,
        g["busy"].as_u64()?,
        g["temp"].as_u64()?,
    ))
}
fn observe(job: &mut Job, child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::ProcessStatus::*;
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    if unsafe {
        K32GetProcessMemoryInfo(
            child.as_raw_handle(),
            &mut m,
            std::mem::size_of_val(&m) as u32,
        )
    } != 0
    {
        job.peak = job
            .peak
            .max((m.PeakWorkingSetSize as u64).div_ceil(1048576));
    }
}
fn run(mut jobs: VecDeque<Job>) -> Result<V> {
    let batch = std::env::args()
        .zip(std::env::args().skip(1))
        .any(|(a, b)| a == "--mode" && b == "batch");
    let learn = std::env::args().any(|x| x == "--learn");
    let path = crate::controls::config()?.join("history.json");
    let mut history = read(&path);
    if !history.is_object() {
        history = json!({})
    }
    if learn {
        for j in &mut jobs {
            j.ram = j
                .ram
                .max(history[&j.category].as_u64().unwrap_or(0).min(16777216))
        }
    }
    let reserve = if batch { 1024 } else { 2048 };
    let ceiling = if batch { 97 } else { 90 };
    if ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("A queue is already running".into());
    }
    STOP.store(false, Ordering::Release);
    note("Checking available memory and CPU…");
    let mut cpu = Cpu::default();
    cpu.sample();
    let mut running: Vec<(Job, Child)> = vec![];
    let mut last = Instant::now();
    let total = jobs.len();
    let mut done = 0;
    let mut failed = false;
    let slots = thread::available_parallelism().map_or(1, |x| x.get() as u64);
    let mut hot = false;
    loop {
        thread::sleep(Duration::from_millis(700));
        running.retain_mut(|(job, child)| {
            if learn {
                observe(job, child)
            }
            match child.try_wait() {
                Ok(None) => true,
                Ok(Some(code)) => {
                    if !code.success() {
                        failed = true
                    } else {
                        done += 1;
                        if learn && job.peak > 0 {
                            history[&job.category] =
                                json!(job.peak.max(history[&job.category].as_u64().unwrap_or(0)));
                        }
                    }
                    last = Instant::now();
                    false
                }
                Err(_) => {
                    failed = true;
                    false
                }
            }
        });
        let stop = failed || STOP.load(Ordering::Acquire);
        if running.is_empty() && (stop || jobs.is_empty() || last.elapsed().as_secs() >= 45) {
            break;
        }
        let claims = crate::agent::claims();
        let held = |name: &str| {
            claims
                .iter()
                .map(|v| v[name].as_u64().unwrap_or(0).min(1 << 30))
                .sum::<u64>()
        };
        let budget = available().0.saturating_sub(
            reserve + held("ram") + running.iter().map(|(j, _)| j.ram).sum::<u64>(),
        );
        let threads = slots
            .saturating_sub(held("threads") + running.iter().map(|(j, _)| j.threads).sum::<u64>());
        if !stop && cpu.sample().is_some_and(|pct| pct < ceiling) {
            let card = if jobs.iter().any(|j| j.vram > 0) {
                gpu()
            } else {
                None
            };
            if let Some((_, _, temp)) = card {
                hot = temp >= 82 || hot && temp >= 76
            }
            let used = held("vram") + running.iter().map(|(j, _)| j.vram).sum::<u64>();
            if let Some(i) = jobs.iter().position(|j| {
                j.threads <= threads
                    && j.ram <= budget
                    && (j.vram == 0
                        || (!hot
                            && !running.iter().any(|(r, _)| r.exclusive)
                            && (!j.exclusive || used == 0)
                            && card.is_some_and(|(free, load, _)| {
                                free >= used + j.vram + 512 && load < ceiling
                            })))
            }) {
                let job = jobs.remove(i).unwrap();
                let mut cmd = Command::new(&job.argv[0]);
                for key in [
                    "OMP_NUM_THREADS",
                    "OPENBLAS_NUM_THREADS",
                    "MKL_NUM_THREADS",
                    "NUMEXPR_NUM_THREADS",
                ] {
                    cmd.env(key, job.threads.to_string());
                }
                cmd.args(&job.argv[1..])
                    .creation_flags(
                        CREATE_NO_WINDOW
                            | if job.front {
                                NORMAL_PRIORITY_CLASS
                            } else {
                                BELOW_NORMAL_PRIORITY_CLASS
                            },
                    )
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                match cmd.spawn() {
                    Ok(child) => {
                        running.push((job, child));
                        last = Instant::now()
                    }
                    Err(_) => failed = true,
                }
            }
        }
        note(&format!(
            "{done} of {total} complete · {} running · {}",
            running.len(),
            if stop {
                "Stopping"
            } else if running.is_empty() {
                "Waiting for resources"
            } else {
                "Queue active"
            }
        ));
    }
    let message = format!(
        "{done} of {total} complete · {}",
        if failed {
            "A job failed"
        } else if jobs.is_empty() {
            "Finished"
        } else if STOP.load(Ordering::Acquire) {
            "Stopped"
        } else {
            "Insufficient resources"
        }
    );
    note(&message);
    ACTIVE.store(false, Ordering::Release);
    if learn {
        save(&path, &history)?;
    }
    if done == total {
        Ok(json!({"message":message}))
    } else {
        Err(message)
    }
}
fn preview(jobs: &VecDeque<Job>) -> V {
    V::Array(jobs.iter().map(|j|json!({"job":j.n,"argv":j.argv,"threads":j.threads,"ram":j.ram,"vram":j.vram,"foreground":j.front,"exclusive_gpu":j.exclusive})).collect())
}
pub fn plan(file: &str, apply: bool) -> Result<V> {
    if !fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= 262144) {
        return Err("Choose a local plan under 256 KiB".into());
    }
    let jobs = parse(&fs::read_to_string(file).map_err(|_| "Cannot open plan")?)?;
    if apply {
        run(jobs)
    } else {
        Ok(preview(&jobs))
    }
}
pub fn action(op: &str) -> Result<V> {
    if op == "queue-stop" {
        STOP.store(true, Ordering::Release);
        return Ok(json!({"message":"No new launches. Running jobs can finish."}));
    }
    if let Some(src) = op.strip_prefix("review:") {
        let jobs = parse(src)?;
        let token = hash(src);
        *REVIEW.lock().unwrap() = Some((token.clone(), src.to_string()));
        return Ok(json!({"token":token,"jobs":preview(&jobs)}));
    }
    let (token, src) = REVIEW.lock().unwrap().take().ok_or("Review a plan first")?;
    if op != format!("run:{token}") {
        return Err("Plan changed. Review again.".into());
    }
    run(parse(&src)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_only() {
        let path = std::env::current_exe().unwrap();
        let src = json!([{"argv":[path,"--help"]},{"argv":[path],"foreground":true}]).to_string();
        let jobs = parse(&src).unwrap();
        assert_eq!(jobs[0].n, 1);
        assert!(parse("[]").is_err());
        assert!(parse(r#"[{"argv":["relative.exe"]}]"#).is_err());
        assert!(parse(&json!([{"argv":[path],"exclusive_gpu":true}]).to_string()).is_err());
        action(&format!("review:{src}")).unwrap();
        assert!(action("run:changed").is_err());
        assert!(!ACTIVE.load(Ordering::Acquire));
    }
}
