//! The language comparison in Rust. palmor's commands call the same functions

use serde::Deserialize;
use std::collections::HashMap;

pub const LOOP: u32 = 5_000_000;
pub const NUMBERS: usize = 200_000;
pub const RECORDS: u32 = 2_000;
pub const STRINGS: u32 = 100_000;
pub const KEYS: u32 = 500_000;

#[derive(Deserialize)]
#[allow(dead_code)]
struct Record {
    id: u32,
    name: String,
    tags: Vec<String>,
    value: f64,
}

pub fn sum_loop(n: u32) -> f64 {
    let mut x = 0;
    for i in 0..i64::from(n) {
        x = (x + i * 7) % 1_000_003;
    }
    x as f64
}

pub fn json(text: &str) -> f64 {
    let records: Vec<Record> = serde_json::from_str(text).unwrap();
    records.iter().map(|r| r.value + r.tags.len() as f64).sum()
}

pub fn strings(n: u32) -> f64 {
    let length = |i: u32| {
        let key = format!("key-{i}");
        let parts: Vec<&str> = key.split('-').collect();
        parts.join("_").to_uppercase().len()
    };
    (0..n).map(length).sum::<usize>() as f64
}

pub fn map(n: u32) -> f64 {
    let mut m: HashMap<String, u64> = HashMap::new();
    for i in 0..n {
        *m.entry(format!("k{}", i % 5000)).or_default() += u64::from(i);
    }
    (m.len() as u64 + m.values().sum::<u64>()) as f64
}
