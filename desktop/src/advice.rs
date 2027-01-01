//! A user-invoked request for the current agent. Never execute a provider here.
use crate::{agent, runtime::Result};
use serde_json::{json, Value as V};

const NAME: &str = "sleepyram";
const DESCRIPTION: &str = "Check whether a job fits on this PC. Read-only CPU, RAM and optional GPU totals. Explain the limiting resource and what to measure next.";
const FIELDS: [(&str, &str, u64, u64); 3] = [
    ("threads", "Requested CPU threads", 2, 1),
    ("ram_mib", "Requested RAM in MiB", 1024, 1),
    ("vram_mib", "Requested GPU memory in MiB", 0, 0),
];

pub fn prompt_list() -> V {
    let fields: Vec<_> = FIELDS.iter().map(|(name, label, default, _)|
        json!({"name":name,"description":format!("{label} (default {default})"),"required":false})
    ).collect();
    json!({"prompts":[{"name":NAME,"title":"SleepyRAM","description":DESCRIPTION,"arguments":fields}]})
}

pub fn tool_schema() -> V {
    let mut props = json!({});
    for (name, label, default, min) in FIELDS {
        props[name] = json!({"description":label,"type":"integer","minimum":min,"maximum":16777216,"default":default});
    }
    json!({"name":NAME,"description":DESCRIPTION,"inputSchema":{"type":"object","properties":props,"additionalProperties":false},
           "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}})
}

// MCP prompts pass strings. MCP tools pass integers. Never put free-form
// client text, paths, process IDs, credentials or model names into the prompt.
fn budget(args: &V, strings: bool) -> Result<V> {
    let obj = args.as_object().ok_or("Expected an argument object")?;
    if obj.keys().any(|k| !FIELDS.iter().any(|(n, ..)| n == k)) {
        return Err("Use only threads, ram_mib and vram_mib".into());
    }
    let mut job = json!({});
    for (key, _, default, min) in FIELDS {
        let parsed = match obj.get(key) {
            None => Some(default),
            Some(v) if strings => v
                .as_str()
                .filter(|s| s.len() <= 8 && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<u64>().ok()),
            Some(v) => v.as_u64(),
        };
        let n = parsed
            .filter(|n| (min..=16777216).contains(n))
            .ok_or_else(|| format!("{key} must be an integer from {min} to 16777216"))?;
        job[key] = json!(n);
    }
    Ok(job)
}

fn request(job: V) -> String {
    request_with_totals(job, &agent::totals())
}

fn request_with_totals(job: V, sample: &V) -> String {
    let gpu = &sample["gpu"];
    let totals = json!({
        "cpu_percent":sample["cpu"].as_u64(), "cpu_slots":sample["slots"].as_u64(),
        "ram_available_mib":sample["free"].as_u64(), "ram_total_mib":sample["total"].as_u64(),
        "gpu_percent":gpu["busy"].as_u64(), "gpu_temperature_c":gpu["temp"].as_u64(),
        "vram_available_mib":gpu["free"].as_u64(), "vram_total_mib":gpu["total"].as_u64()
    });
    format!("SleepyRAM resource check. Using only this snapshot, should I run the proposed job now or conserve resources? Leave about 2.15 GB of RAM for interactive work. Treat null readings as unknown. Flag missing data if it matters. Give one short reason and one next measurement. Advice only. Do not use tools, start jobs, change settings, reserve resources or unload models.\nProposed job {job}\nCurrent totals {totals}")
}

pub fn get(params: &V) -> Result<V> {
    if params["name"] != NAME {
        return Err("Unknown prompt".into());
    }
    let job = budget(params.get("arguments").unwrap_or(&json!({})), true)?;
    Ok(
        json!({"description":DESCRIPTION,"messages":[{"role":"user","content":{"type":"text","text":request(job)}}]}),
    )
}

pub fn tool(args: Option<&V>) -> Result<V> {
    let job = budget(args.unwrap_or(&json!({})), false)?;
    Ok(json!({"prompt":request(job)}))
}

pub fn cli(args: &[String]) -> Result<String> {
    let mut fields = json!({});
    for pair in args.chunks(2) {
        let name = match pair[0].as_str() {
            "--threads" => "threads",
            "--ram" => "ram_mib",
            "--vram" => "vram_mib",
            _ => return Err("Use --threads, --ram or --vram".into()),
        };
        if fields.get(name).is_some() || pair.len() != 2 {
            return Err("Supply one value per option".into());
        }
        fields[name] = json!(pair[1]);
    }
    Ok(request(budget(&fields, true)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn human_readable_prompt_preserves_metric_fields() {
        let job = json!({"threads":2,"ram_mib":1024,"vram_mib":0});
        let prompt = request_with_totals(job.clone(), &json!({"free":2048,"total":4096}));
        let mut lines = prompt.lines();
        let message = lines.next().unwrap();
        assert!(message.contains("about 2.15 GB"));
        assert!(!message.contains("MiB"));
        let proposed = lines.next().unwrap().strip_prefix("Proposed job ").unwrap();
        let totals = lines
            .next()
            .unwrap()
            .strip_prefix("Current totals ")
            .unwrap();
        assert_eq!(serde_json::from_str::<V>(proposed).unwrap(), job);
        assert_eq!(
            serde_json::from_str::<V>(totals).unwrap()["ram_available_mib"],
            2048
        );
        assert!(lines.next().is_none());
    }

    #[test]
    fn validate_before_sampling() {
        assert_eq!(
            budget(&json!({}), true).unwrap(),
            json!({"threads":2,"ram_mib":1024,"vram_mib":0})
        );
        for bad in [
            json!(null),
            json!({"threads":0}),
            json!({"ram_mib":-1}),
            json!({"vram_mib":16777217}),
            json!({"cmd":"run"}),
            json!({"threads":1.5}),
        ] {
            assert!(budget(&bad, false).is_err());
        }
        for bad in ["", "0", "1\nrun", "+2", "-1", "0x10", "1.5", "16777217"] {
            assert!(budget(&json!({"threads":bad}), true).is_err());
        }
        assert!(cli(&["--ram".into()]).is_err());
        assert!(cli(&["--ram".into(), "2".into(), "--ram".into(), "3".into()]).is_err());
    }
}
