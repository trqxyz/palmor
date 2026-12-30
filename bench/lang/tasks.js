// The language comparison in JavaScript, for Node and for palmor
const LOOP = 5_000_000, NUMBERS = 200_000, RECORDS = 2_000, STRINGS = 100_000, KEYS = 500_000;
const ROUNDS = 6;

function numbers() {
  const list = new Int32Array(NUMBERS);
  for (let i = 0, s = 42; i < NUMBERS; i++) list[i] = s = (s * 48271) % 2147483647;
  return list;
}
function records() {
  return JSON.stringify(Array.from({ length: RECORDS }, (_, i) => ({ id: i, name: "item " + i, tags: ["a", "b"], value: i + 0.5 })));
}
const input = { numbers: numbers(), text: records() };

const tasks = {
  loop() {
    let x = 0;
    for (let i = 0; i < LOOP; i++) x = (x + i * 7) % 1000003;
    return x;
  },
  sort() {
    return input.numbers.slice().sort()[100];
  },
  json() {
    let sum = 0;
    for (const r of JSON.parse(input.text)) sum += r.value + r.tags.length;
    return sum;
  },
  strings() {
    let n = 0;
    for (let i = 0; i < STRINGS; i++) n += ("key-" + i).split("-").join("_").toUpperCase().length;
    return n;
  },
  map() {
    const m = new Map();
    for (let i = 0; i < KEYS; i++) {
      const key = "k" + (i % 5000);
      m.set(key, (m.get(key) ?? 0) + i);
    }
    let sum = m.size;
    for (const v of m.values()) sum += v;
    return sum;
  },
};

async function measure(tasks) {
  const out = {};
  for (const [name, task] of Object.entries(tasks)) {
    const ms = [];
    let result;
    for (let i = 0; i < ROUNDS; i++) {
      const start = performance.now();
      result = await task();
      ms.push(performance.now() - start);
    }
    out[name] = { ms, result };
  }
  return out;
}

if (globalThis.process?.versions?.node) measure(tasks).then((out) => console.log(JSON.stringify(out)));
