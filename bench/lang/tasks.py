"""The language comparison in Python"""
import json
import time

LOOP, NUMBERS, RECORDS, STRINGS, KEYS = 5_000_000, 200_000, 2_000, 100_000, 500_000
ROUNDS = 6


def make_numbers():
    s, out = 42, []
    for _ in range(NUMBERS):
        s = s * 48271 % 2147483647
        out.append(s)
    return out


numbers = make_numbers()
text = json.dumps([dict(id=i, name=f"item {i}", tags=["a", "b"], value=i + 0.5) for i in range(RECORDS)],
                  separators=(",", ":"))


def loop():
    x = 0
    for i in range(LOOP):
        x = (x + i * 7) % 1000003
    return x


def sort():
    return sorted(numbers)[100]


def parse():
    return sum(r["value"] + len(r["tags"]) for r in json.loads(text))


def strings():
    n = 0
    for i in range(STRINGS):
        n += len("_".join(f"key-{i}".split("-")).upper())
    return n


def hash_map():
    m = {}
    for i in range(KEYS):
        key = f"k{i % 5000}"
        m[key] = m.get(key, 0) + i
    return len(m) + sum(m.values())


out = {}
for name, task in dict(loop=loop, sort=sort, json=parse, strings=strings, map=hash_map).items():
    ms = []
    for _ in range(ROUNDS):
        start = time.perf_counter()
        result = task()
        ms.append((time.perf_counter() - start) * 1000)
    out[name] = dict(ms=ms, result=result)
print(json.dumps(out))
