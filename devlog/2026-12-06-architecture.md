# 2026-12-06 Architecture decision: batch stages, CPU and CUDA backends

## Context

The C++ core descends from a mid-2000s design: every object updates itself through virtual calls, objects
sit in intrusive linked lists per grid cell, and one thread walks each continent. The profile showed what
that costs on a modern CPU: IPC 0.43, 37-39% cache misses, 1.74 of 12 threads busy. The hardware this server
is heading for adds two GTX 1080 Ti (Pascal, sm_61, 11 GB each, no NVLink).

## Decision

1. The tick is a pipeline of batch stages over packed arrays (one array per field), not a walk over objects.
2. Each stage declares its read and write set; a work-stealing pool runs non-conflicting stages together.
3. Stages that are pure batch functions have one interface and two backends: CPU (reference) and CUDA.
4. CUDA results must equal CPU results bit for bit: integer cell coordinates for spatial work, sorted outputs.
   Replay tests therefore compare 1 thread vs N threads and CPU vs GPU.
5. The backend is picked per stage by a break-even measurement at startup; with no GPU the server still runs.
6. GPU 1 runs simulation kernels (spatial index, visibility and aggro queries, ray casts, bot scoring,
   population agents); GPU 0 keeps the chat LLM.
7. Bot AI becomes feature tables + utility scoring + per-bot planner; personality is parameters, not code.

## Why not everything on the GPU

Spells, auras, scripts and packet building are branchy per-object logic: GPUs lose there. Measured
GPU-shaped work at 1000 bots is ~7 ms of a ~60 ms tick (2-3 ms net after transfers). The share grows with
observers, bots and population agents, so the interfaces come first and each CUDA backend is enabled only
where the benchmark says it is faster.

## Toolchain facts

- CUDA 13 dropped Pascal; CUDA 12.x is the last line for sm_61. WSL has CUDA 12.6 and sees the RTX 4070.
- Host side in Rust via `cudarc` (loads libcuda at runtime), kernels in CUDA C++.

## Small war story: copying the databases

`mysqldump` of the login database silently produced 32 of 41 tables in the copy: three triggers were owned by
`root`, the restricted copy user could not recreate them, and the import stopped at the first trigger.
Stripping the `DEFINER` clause fixed it. Lesson: compare table and trigger counts after every copy.
