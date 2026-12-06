# Replay trace format (v1)

Written by the C++ server in deterministic mode and by the Rust server, read by `digest-diff`.
Text, one record per line, ticks strictly increasing between groups, `#` lines are metadata.

```
# twtrace 1
# build=<sha> seed=<u64> scenario=<name>
T <tick> <map>:<instance> <entity_count> <hash>
E <tick> <map>:<instance> <guid> <hash>
P <tick> <account_id> <packet_count> <hash>
```

- `tick`: decimal, starts at 1 for the first world update after the scenario starts.
- `guid`, `hash`: lowercase hexadecimal, no `0x`.
- `E` lines are optional (detail level 1). They let `digest-diff` name the entity that changed.

## Hashes

All hashes are 64-bit FNV-1a (offset `0xcbf29ce484222325`, prime `0x100000001b3`) over little-endian bytes.

| Record | Bytes hashed, in order |
|---|---|
| entity | guid (u64), type id (u8), x, y, z, o each as `round(v * 1000)` (i32), every update field value (u32, index 0..count) |
| map (`T`) | for each entity in ascending GUID order: guid (u64), entity hash (u64) |
| session (`P`) | for each packet sent during the tick, in send order: opcode (u16), size (u32), payload |

Positions are quantized to 1/1000 yard so float noise below that does not count as a difference.
Update fields are the client-visible state (health, power, flags, auras, ...); floats among them are compared bit for bit.
