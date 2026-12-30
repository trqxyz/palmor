//! The language comparison inside palmor: the tasks in the page's JavaScript, then the same
//! tasks as Rust commands called from it. Prints the times as JSON and exits.

use palmor::{App, Bytes, Value, command};

#[command]
fn sum_loop(n: u32) -> f64 {
    tasks::sum_loop(n)
}
#[command]
fn sort(list: Bytes) -> Bytes {
    let mut list: Vec<i32> = list
        .0
        .chunks_exact(4)
        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    list.sort_unstable();
    Bytes(list.iter().flat_map(|n| n.to_le_bytes()).collect())
}
#[command]
fn parse(text: String) -> f64 {
    tasks::json(&text)
}
#[command]
fn strings(n: u32) -> f64 {
    tasks::strings(n)
}
#[command]
fn map(n: u32) -> f64 {
    tasks::map(n)
}
#[command]
fn add(a: f64, b: f64) -> f64 {
    a + b
}
#[command]
fn report(data: Value) {
    println!("{data}");
    std::process::exit(0);
}

const PAGE: &str = r##"
import { invoke } from "palmor";
const commands = {
  loop: () => invoke("sum_loop", { n: LOOP }),
  sort: async () => new Int32Array(await invoke("sort", { list: new Uint8Array(input.numbers.buffer) }))[100],
  json: () => invoke("parse", { text: input.text }),
  strings: () => invoke("strings", { n: STRINGS }),
  map: () => invoke("map", { n: KEYS }),
};
const js = await measure(tasks);
const rust = await measure(commands);
const calls = [];
for (let round = 0; round < ROUNDS; round++) {
  const start = performance.now();
  for (let i = 0; i < 1000; i++) await invoke("add", { a: i, b: 1 });
  calls.push(performance.now() - start); // ms per 1000 calls = µs per call
}
invoke("report", { data: { js, rust, call_us: calls } });
"##;

fn main() -> Result<(), palmor::Error> {
    let tasks = include_str!("../../../../bench/lang/tasks.js");
    App::new("compare-lang")
        .html(format!(
            "<!doctype html><p>Measuring</p><script type=module>{tasks}\n{PAGE}</script>"
        ))
        .commands(palmor::commands![
            sum_loop, sort, parse, strings, map, add, report
        ])
        .run()
}
