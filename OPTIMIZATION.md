# Optimization levels

    argon run -3 program.arg
    argon build -3 program.arg      # writes program.argonc

Without a level, `run` and `build` behave as before (`-0`, and `build` writes `.argc`).

| Level | Adds |
|-------|------|
| `-0` | Nothing: the compiler output, unchanged |
| `-1` | Constant propagation and folding, algebraic identities, branch and jump cleanup, unreachable code, unused variables, peephole |
| `-2` | Dead stores, common subexpressions, invariant loop conditions, unused functions, frame compaction |
| `-3` | Inlining of small straight-line functions, fused operand instructions |
| `-4` | Larger inline limit and more rounds |

The passes live in `src/compiler/optimization/` and run after type checking, so compile errors
are the same at every level. Each round's result is validated before it is kept.

## Behaviour notes

* Inlining is off for programs that read `stack_trace`.
* An inlined call uses no call frame, so a program exactly at the recursion limit can succeed
  at `-3` where `-0` raises `StackOverflow`.
* A function is inlined only if its declared parameter types are proven at the call site. A value
  that came out of another call is not proven.
* Unused containers are never allocated, so `gc` module counts can differ between levels.
* Files with fused instructions use format `0x010E` and need this VM. Others stay version 14.

## Not implemented

Tail calls (they would change stack traces and `StackOverflow` behaviour), incremental GC (needs
write barriers), loop unrolling, strength reduction, induction variables, function
specialization, and register allocation (the VM is stack based).

## Garbage collector

`ARGON_GC_GENERATIONAL=1` adds young-generation collections. It is off by default: in the
benchmarks it helped `map_records` and slowed `cycle_churn` and `live_heap`.
`ARGON_GC_STATS=1` also reports average pause, peak registered containers, allocation rate,
share of run time spent collecting and peak resident memory.

A non-capturing function is now one shared value instead of a new allocation at each reference,
at every level.

## Measured (median of 5 runs, seconds, one shared Linux machine)

| Program | Before | -0 | -2 | -3 | -4 |
|---|---|---|---|---|---|
| fib | 1.99 | 1.44 | 1.39 | 1.28 | 1.29 |
| loop_sum | 2.34 | 2.29 | 2.40 | 1.85 | 1.90 |
| native_calls | 1.60 | 1.57 | 1.53 | 1.42 | 1.50 |
| typed_array_sum | 1.56 | 1.64 | 1.61 | 1.47 | 1.49 |
| alloc_churn | 2.03 | 1.82 | 1.98 | 1.91 | 1.77 |
| cycle_churn | 2.80 | 2.66 | 2.47 | 2.51 | 2.46 |
| live_heap | 1.16 | 1.07 | 1.04 | 0.96 | 1.08 |
| map_records | 4.02 | 3.69 | 3.81 | 3.71 | 3.72 |

Differences of about 10% are within the noise seen on this machine. Peak memory did not change
between levels. Build time stayed around 2 ms for these programs.
