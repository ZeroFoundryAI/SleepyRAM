//! Six deterministic vector jobs with alternating launch order and verified outputs.
use crate::runtime::*;
use serde_json::{json, Value};
use std::{thread, time::Instant};
fn job(seed: usize) -> u64 {
    let mut x = seed as u64 + 1;
    let mut rand = || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((x >> 40) as f32) / 16777216.
    };
    let vectors: Vec<f32> = (0..8192 * 128).map(|_| rand()).collect();
    let mut check = 0u64;
    for _ in 0..16 {
        let query: Vec<_> = (0..128).map(|_| rand()).collect();
        let mut best = (0, 0f32);
        for (i, row) in vectors.chunks_exact(128).enumerate() {
            let dot = row.iter().zip(&query).map(|(x, y)| x * y).sum();
            if dot > best.1 {
                best = (i, dot)
            }
        }
        check = check.wrapping_mul(8193).wrapping_add(best.0 as u64)
    }
    check
}
pub fn pairs(count: u32) -> Result<Value> {
    if !(1..=32).contains(&count) {
        return Err("Choose 1 to 32 pairs".into());
    }
    let mut rows = vec![];
    let mut expected = None;
    for i in 0..=count {
        let mut row = json!({});
        for managed in [i % 2 == 0, i % 2 != 0] {
            if available().0 < 3584 {
                return Err("Insufficient free memory".into());
            }
            let t = Instant::now();
            let mut first = 0.;
            let mut result = vec![];
            let limit = if managed {
                thread::available_parallelism()
                    .map_or(1, |n| n.get().saturating_sub(1))
                    .clamp(1, 4)
            } else {
                6
            };
            for group in (0..6).collect::<Vec<_>>().chunks(limit) {
                let work: Vec<_> = group
                    .iter()
                    .map(|&n| thread::spawn(move || job(n)))
                    .collect();
                for j in work {
                    result.push(j.join().map_err(|_| "Search failed")?);
                    if result.len() == 1 {
                        first = t.elapsed().as_secs_f64()
                    }
                }
            }
            row[if managed { "bounded" } else { "parallel" }] =
                json!({"first":first,"seconds":t.elapsed().as_secs_f64()});
            if expected.get_or_insert(result.clone()) != &result {
                return Err("Vector outputs differed".into());
            }
        }
        if i > 0 {
            rows.push(row)
        }
    }
    Ok(json!({"pairs":rows,"verified":true,"jobs":6}))
}
