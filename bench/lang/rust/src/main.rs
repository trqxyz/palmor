use serde_json::{Map, Value, json};
use std::hint::black_box;
use std::time::Instant;
use tasks::*;

fn main() {
    let mut s = 42i64;
    let numbers: Vec<i32> = std::iter::repeat_with(|| {
        s = s * 48271 % 2_147_483_647;
        s as i32
    })
    .take(NUMBERS)
    .collect();
    let records: Vec<Value> = (0..RECORDS)
        .map(|i| json!({ "id": i, "name": format!("item {i}"), "tags": ["a", "b"], "value": f64::from(i) + 0.5 }))
        .collect();
    let text = serde_json::to_string(&records).unwrap();

    let mut out = Map::new();
    let mut measure = |name: &str, task: &dyn Fn() -> f64| {
        let (mut ms, mut result) = (Vec::new(), 0.0);
        for _ in 0..6 {
            let start = Instant::now();
            result = task();
            ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        out.insert(name.into(), json!({ "ms": ms, "result": result }));
    };
    measure("loop", &|| sum_loop(black_box(LOOP)));
    measure("sort", &|| {
        let mut list = numbers.clone();
        list.sort_unstable();
        f64::from(list[100])
    });
    measure("json", &|| json(&text));
    measure("strings", &|| strings(black_box(STRINGS)));
    measure("map", &|| map(black_box(KEYS)));
    println!("{}", Value::from(out));
}
