# tortoise-rs

Rust rewrite of the Tortoise WoW server (vMaNGOS core, TortoiseBots, Azeroth Voices) for a single-player MMO:
as many bots as the hardware carries, behaving like people. The C++ server is the reference while the port grows.

Plan: https://claude.ai/artifact/23yAF3QrrMWWXSGBgRatAS

## Layout

| Path | What |
|---|---|
| `crates/tw-testkit` | replay traces, `digest-diff` (first tick where two runs differ) |
| `docs/` | formats and design notes; `docs/book/` holds the documentation site settings |
| `devlog/` | dated journal of the port, raw material for the blog and the talk |
| `../oracle/` | C++ reference build (git worktrees, branch `oracle`), never installed into `../server` |

## Build

The toolchain lives in `~/.cargo/bin` (not on PATH by default):

```
export PATH=$HOME/.cargo/bin:$PATH
cargo test
cargo run -p tw-testkit --bin digest-diff -- a.trace b.trace
```

## Documentation

The design notes and the devlog are also a website (mdBook, static HTML): `tools/docs/build.sh` builds it
into `target/docs/index.html`; `tools/docs/build.sh serve` serves it on http://localhost:3000. The sidebar
picks up new devlog entries by itself. mdBook comes from `cargo install mdbook --locked`.

## Database

Copies only: `twrs_*` databases, user `tortoise_rs` (credentials in `~/.config/tortoise-rs/my.cnf`).
The live `tw_*` databases are read for copying, never written.
