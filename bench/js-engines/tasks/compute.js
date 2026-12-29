globalThis.loop = () => { let x = 0; for (let i = 0; i < 1000000; i++) x = (x + i * 7) % 1000003; return x; };
globalThis.sort = () => { let s = 42; const a = Array.from({ length: 50000 }, () => (s = (s * 1103515245 + 12345) & 0x7fffffff)); a.sort((p, q) => p - q); return a[100]; };
globalThis.json = () => { const o = Array.from({ length: 2000 }, (_, i) => ({ id: i, name: "item " + i, tags: ["a", "b"], v: i / 3 })); let n = 0; for (let i = 0; i < 5; i++) n += JSON.parse(JSON.stringify(o)).length; return n; };
globalThis.string = () => { let n = 0; for (let i = 0; i < 20000; i++) n += ("key-" + i).split("-").join("_").toUpperCase().length; return n; };
globalThis.map = () => { const m = new Map(); for (let i = 0; i < 100000; i++) m.set("k" + (i % 5000), i); let n = 0; for (const v of m.values()) n += v; return n; };
globalThis.host = () => { let n = 0; for (let i = 0; i < 200000; i++) n = hostAdd(n, 1); return n; };
