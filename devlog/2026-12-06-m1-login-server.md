# 2026-12-06 M1: the login server in Rust

## What moved

`realmd` (3.4k lines of C++ plus 1.6k of shared auth code) became four crates:

| Crate | Lines (approx.) | Job |
|---|---:|---|
| `tw-common` | 90 | reads the existing MaNGOS `.conf` files unchanged |
| `tw-auth` | 600 | SRP6 (server and client side), auth packets, randomness |
| `tw-db` | 80 | MaNGOS connection strings, MySQL pool (no TLS, pure Rust) |
| `realmd-rs` | 330 | the server: one thread per connection, realm list cache |

Dropped on purpose (solo server): PIN/TOTP grid, geolocking, shop-coin login block, e-mail verification,
patch download, connection throttling, failed-login bans, PROXY headers.

## How we know it is right

1. **Known-answer test against the C++ code.** A 150-line C++ program built from the reference
   `BigNumber` and `Sha1Hash` replays `_SetVSFields`, `_HandleLogonChallenge` and `_HandleLogonProof`
   for 200 random inputs (every 16th with a leading-zero password hash). The Rust server reproduces
   v, B, K, M and M2 byte for byte. It passed on the first run.
2. **50 seeded client/server roundtrips** in unit tests, plus wrong-password rejection.
3. **End to end** against a copy of the login database: `auth-probe` (a headless 1.12 client written for
   this) logs in, gets the realm list, and resumes the session with the reconnect handshake. The account
   row afterwards holds exactly what the C++ server writes (`os = niW`, `platform = 68x`, uppercase hex key).

## The subtle part

The 1.12 protocol hashes big numbers in their *minimal* little-endian form, but sends them padded to
fixed sizes. `BigNumber::AsByteArray()` without a size drops trailing zero bytes; with a size it pads.
Mixing the two up breaks roughly one login in 256 (whenever the top byte of K or M is zero), which is
the kind of bug that survives every quick test. The first end-to-end run happened to produce a 39-byte
session key, so that path is exercised from day one.

## Numbers

- Tests: 14 in the auth/common crates, 0 clippy warnings.
- Crates pulled in: `num-bigint`, `sha1`, `getrandom`, `mysql` (minimal features); all pure Rust or
  portable C-free code paths, no OpenSSL.
