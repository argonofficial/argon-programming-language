#!/usr/bin/env python3
"""Generates the benchmark programs. One "computation" = one iteration of the benchmark body
(for fib: one call), so computations/sec = iterations / wall seconds."""
import json, sys, os

NODE = "struct Node {\n    id: Int\n    links: Any[]\n}\n"

def fib_calls(n):
    a, b = 0, 1
    for _ in range(n + 1):
        a, b = b, a + b
    return 2 * a - 1            # calls of the naive recursive fib(n)

def programs(scale=1.0):
    s = lambda n: int(n * scale)
    P = {}
    n = s(5_000_000)
    P["loop_sum"] = (n, f"let sum = 0\nfor (i in 0..<{n}) {{\n    sum = sum + i % 7\n}}\noutln(sum)\n",
                     "integer loop, no allocation")
    P["fib"] = (fib_calls(32), "fn fib(n: Int) -> Int {\n    if n < 2 {\n        return n\n    }\n    return fib(n - 1) + fib(n - 2)\n}\noutln(fib(32))\n",
                "recursive calls, no allocation")
    n = s(2_000_000)
    P["native_calls"] = (n, f"from math import sqrt\nlet acc = 0.0\nfor (i in 0..<{n}) {{\n    acc = acc + sqrt(i)\n}}\noutln(acc > 0.0)\n",
                         "math.sqrt native call per iteration")
    n = s(1_000_000)
    P["typed_array_sum"] = (n, f"let a: Int[] = []\nfor (i in 0..<{n}) {{\n    a.push(i)\n}}\nlet total = 0\nfor (x in a) {{\n    total = total + x\n}}\noutln(total)\n",
                            "Int[] push + sum (typed arrays are not tracked)")
    n = s(600_000)
    P["alloc_churn"] = (n, NODE + f"let total = 0\nfor (i in 0..<{n}) {{\n    let p = Node(i, [i, i + 1])\n    let q = [p, [i]]\n    total = total + p.id + q.length\n}}\noutln(total)\n",
                        "4 short-lived acyclic containers per iteration (worst case for bookkeeping)")
    n = s(600_000)
    P["map_records"] = (n, f"let rows = []\nlet total = 0\nfor (i in 0..<{n}) {{\n    let rec = {{ id: i, name: \"user\", score: 1.5 }}\n    if i % 100 == 0 {{\n        rows.push(rec)\n    }}\n    total = total + rec[\"id\"]\n}}\noutln(total, rows.length)\n",
                        "one Map of String, Any per iteration, 1% kept")
    n = s(200_000)
    P["live_heap"] = (2 * n, NODE + f"let items = []\nfor (i in 0..<{n}) {{\n    items.push(Node(i, [i]))\n}}\nlet total = 0\nfor (node in items) {{\n    total = total + node.id\n}}\noutln(total, items.length)\n",
                      "build 200k live structs (400k containers), then read them all")
    n = s(600_000)
    P["cycle_churn"] = (n, NODE + f"let kept = 0\nfor (i in 0..<{n}) {{\n    let n = Node(i, [])\n    n.links.push(n)\n    let a = []\n    a.push(a)\n    kept = kept + n.id % 2\n}}\noutln(kept)\n",
                        "a self-referencing struct and array per iteration (garbage that Rc cannot free)")
    return P

if __name__ == "__main__":
    scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
    os.makedirs("progs", exist_ok=True)
    meta = {}
    for name, (n, src, note) in programs(scale).items():
        open(f"progs/{name}.arg", "w").write(src)
        meta[name] = {"computations": n, "note": note}
    json.dump(meta, open("progs/meta.json", "w"), indent=1)
    print(json.dumps({k: v["computations"] for k, v in meta.items()}))
