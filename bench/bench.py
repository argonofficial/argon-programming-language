#!/usr/bin/env python3
"""Runs each benchmark program with --no-gc and --gc (interleaved), records wall time and peak RSS.
usage: bench.py <reps> <name> [<name> ...]      results are merged into results.json"""
import json, os, subprocess, sys, time, statistics, resource

BIN = os.environ.get("ARGON_BIN", os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "target", "release", "argon"))

def run_once(mode, prog, stats=False):
    env = dict(os.environ)
    env.pop("ARGON_GC", None)
    if stats:
        env["ARGON_GC_STATS"] = "1"
    t0 = time.perf_counter()
    pid = os.fork()
    if pid == 0:
        fd = os.open(os.devnull, os.O_WRONLY)
        os.dup2(fd, 1)
        if not stats:
            os.dup2(fd, 2)
        os.execve(BIN, [BIN, "run", mode, prog], env)
    _, status, ru = os.wait4(pid, 0)
    wall = time.perf_counter() - t0
    return wall, ru.ru_maxrss / 1024.0, os.WEXITSTATUS(status)

def main():
    reps = int(sys.argv[1]); names = sys.argv[2:]
    meta = json.load(open("progs/meta.json"))
    try:
        results = json.load(open("results.json"))
    except FileNotFoundError:
        results = {}
    for name in names:
        prog = f"progs/{name}.arg"
        samples = {"--no-gc": [], "--gc": []}
        rss = {"--no-gc": [], "--gc": []}
        for rep in range(reps):
            order = ["--no-gc", "--gc"] if rep % 2 == 0 else ["--gc", "--no-gc"]
            for mode in order:
                wall, mb, code = run_once(mode, prog)
                assert code == 0, (name, mode, code)
                samples[mode].append(wall); rss[mode].append(mb)
        # one extra run to capture collector statistics
        env_stats = subprocess.run([BIN, "run", "--gc", prog], capture_output=True, text=True,
                                   env={**os.environ, "ARGON_GC_STATS": "1"}).stderr.strip()
        n = meta[name]["computations"]
        entry = {"computations": n, "note": meta[name]["note"], "reps": reps, "gc_stats": env_stats}
        for mode, key in (("--no-gc", "off"), ("--gc", "on")):
            med = statistics.median(samples[mode])
            entry[key] = {"median_s": med, "min_s": min(samples[mode]), "max_s": max(samples[mode]),
                          "per_sec": n / med, "peak_rss_mb": statistics.median(rss[mode])}
        results[name] = entry
        json.dump(results, open("results.json", "w"), indent=1)
        off, on = entry["off"], entry["on"]
        print(f"{name:16s} off {off['median_s']:.3f}s {off['per_sec']:>12,.0f}/s {off['peak_rss_mb']:7.1f}MB | "
              f"on {on['median_s']:.3f}s {on['per_sec']:>12,.0f}/s {on['peak_rss_mb']:7.1f}MB | {env_stats}")
main()
