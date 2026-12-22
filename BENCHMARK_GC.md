# How the cycle collector performs

This page shares the measured cost and benefit of Argon's backup cycle collector. The short version: in most programs it costs very little, in programs that allocate heavily it costs around a fifth of the speed, and in programs that create cycles it saves a huge amount of memory.

## How we measured

- **Machine:** x86_64, Intel Xeon, with 1 vCPU and 4 GB of RAM, in a shared sandbox.
- **Build:** a release build with Rust 1.75.
- **Method:** each program was run 7 times in each mode, with the order alternating, and we took the median wall-clock time.
- **What counts as a computation:** one pass through the benchmark's loop body. For `fib`, it is one call.
- **Peak memory** is the maximum resident set size.
- **"GC off"** means `argon run --no-gc`, which is plain reference counting, as it was before the collector existed. **"GC on"** means `argon run --gc`.

## The results

| Benchmark | Computations | GC off (comp/s) | GC on (comp/s) | Change | Peak mem off | Peak mem on |
|---|---:|---:|---:|---:|---:|---:|
| loop_sum | 20,000,000 | 7,264,971 | 7,157,037 | -1.5% | 9 MB | 9 MB |
| fib | 7,049,155 | 5,121,758 | 5,085,446 | -0.7% | 9 MB | 9 MB |
| native_calls | 8,000,000 | 7,106,099 | 7,181,958 | +1.1% | 9 MB | 9 MB |
| typed_array_sum | 4,000,000 | 2,768,553 | 2,773,496 | +0.2% | 95 MB | 95 MB |
| alloc_churn | 2,400,000 | 2,084,696 | 1,680,865 | -19.4% | 9 MB | 9 MB |
| map_records | 2,400,000 | 1,243,969 | 984,009 | -20.9% | 15 MB | 24 MB |
| live_heap | 1,600,000 | 3,028,652 | 2,388,639 | -21.1% | 217 MB | 229 MB |
| cycle_churn | 2,400,000 | 1,395,221 | 1,410,814 | +1.1% | 1286 MB | 9 MB |

Across all 8 programs, the geometric mean of GC-on throughput divided by GC-off throughput is 0.918. In other words, the collector costs a little over 8% of speed on average in this mix of programs.

## What the numbers tell us

- **Plain computation and calls** (`loop_sum`, `fib`, `native_calls`, `typed_array_sum`) are essentially unaffected. The differences are within about 1.5%.
- **Allocation-heavy programs** (`alloc_churn`, `map_records`, `live_heap`) slow down by roughly 19% to 21%, because the collector has more objects to keep track of.
- **Programs that create cycles** are where the collector earns its keep. In `cycle_churn`, peak memory drops from 1286 MB to 9 MB, with no loss of speed.

## Reproducing the results

From the `bench/` folder, run `cargo build --release`, then `python3 gen.py 4`, and then:

`python3 bench.py 7 loop_sum fib native_calls typed_array_sum alloc_churn map_records live_heap cycle_churn`

The collector statistics for each program are stored in `results.json`.
