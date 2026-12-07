#!/usr/bin/env python3
"""
@brief Drives the C++ reference server (oracle) for replay tests.

Subcommands:
  snapshot <name>                     dump the twrs_* databases to oracle/run/snapshots/<name>/
  run <name> --bots N --ticks T --seed S [--detail] [--snapshot base]
                                      restore the snapshot, write a config, run mangosd deterministically,
                                      leave the trace in oracle/run/<name>/trace.txt
  serve <name> --bots N [--no-restore] start mangosd in normal (wall-clock) mode in the background on port 8190
  stop <name>                         stop a server started with serve
  restore [snapshot]                  restore the twrs_* copies to a snapshot (default base)

Only the twrs_* copies are touched; the live tw_* databases and ~/tortoise-wow/server are never written.
"""

import argparse
import configparser
import hashlib
import concurrent.futures
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HOME = Path.home()
WORKSPACE = HOME / "tortoise-wow"
LIVE_ETC = WORKSPACE / "server" / "etc"
ORACLE = WORKSPACE / "oracle"
BINARY = ORACLE / "build" / "src" / "mangosd" / "mangosd"
RUN_ROOT = ORACLE / "run"
MYCNF = HOME / ".config" / "tortoise-rs" / "my.cnf"
DATABASES = ["logon", "world", "char", "logs"]
DEFINER = re.compile(rb"(/\*!50017 )?DEFINER=`[^`]+`@`[^`]+`(\s*\*/)? ?")


def db_credentials():
    """@brief Reads user and password of the tortoise_rs database user."""
    cnf = configparser.ConfigParser()
    cnf.read(MYCNF)
    return cnf["client"]["user"], cnf["client"]["password"]


def mysql(*args, stdin=None):
    """@brief Runs the mysql client as tortoise_rs; raises on failure."""
    subprocess.run(["mysql", f"--defaults-file={MYCNF}", *args], stdin=stdin, check=True)


def snapshot(name):
    """@brief Dumps every twrs_* database, without DEFINER clauses so the copy user can restore triggers."""
    target = RUN_ROOT / "snapshots" / name
    target.mkdir(parents=True, exist_ok=True)
    for db in DATABASES:
        dump = subprocess.run(
            ["mysqldump", f"--defaults-file={MYCNF}", "--single-transaction", "--no-tablespaces",
             "--routines", "--triggers", "--events", f"twrs_{db}"],
            check=True, capture_output=True).stdout
        (target / f"{db}.sql").write_bytes(DEFINER.sub(b"", dump))
        print(f"snapshot {name}: twrs_{db} {len(dump) >> 20} MB")


def restore_one(name, db):
    """@brief Recreates one twrs_* database from a snapshot file."""
    mysql("-e", f"DROP DATABASE IF EXISTS twrs_{db}; CREATE DATABASE twrs_{db} CHARACTER SET utf8mb4;")
    with open(RUN_ROOT / "snapshots" / name / f"{db}.sql", "rb") as dump:
        mysql(f"twrs_{db}", stdin=dump)
    return db


def restore(name):
    """@brief Restores all databases of a snapshot in parallel."""
    start = time.time()
    with concurrent.futures.ThreadPoolExecutor(len(DATABASES)) as pool:
        list(pool.map(lambda db: restore_one(name, db), DATABASES))
    # Test account for the headless clients (password = name); exists in every restored state.
    test_hash = hashlib.sha1(b"RSTEST:RSTEST").hexdigest().upper()
    mysql("twrs_logon", "-e", f"DELETE FROM account WHERE username='RSTEST'; "
          f"INSERT INTO account (username, sha_pass_hash) VALUES ('RSTEST', '{test_hash}');")
    print(f"restored snapshot {name} in {time.time() - start:.0f} s")


def write_config(source, target, overrides):
    """@brief Copies a config file, replacing keys that exist and appending the rest."""
    pending = dict(overrides)
    lines = []
    for line in source.read_text(errors="replace").splitlines():
        key = line.split("=", 1)[0].strip()
        if "=" in line and not line.lstrip().startswith("#") and key in pending:
            lines.append(f"{key} = {pending.pop(key)}")
        else:
            lines.append(line)
    lines += [f"{k} = {v}" for k, v in pending.items()]
    target.write_text("\n".join(lines) + "\n")
    target.chmod(0o600)


def configure(run_dir, args):
    """@brief Writes mangosd.conf, aiplayerbot.conf and module configs for one deterministic run."""
    user, password = db_credentials()
    etc = run_dir / "etc"
    (etc / "modules").mkdir(parents=True, exist_ok=True)
    (run_dir / "logs").mkdir(exist_ok=True)
    dbinfo = lambda db: f'"127.0.0.1;3306;{user};{password};twrs_{db}"'
    write_config(LIVE_ETC / "mangosd.conf", etc / "mangosd.conf", {
        "LoginDatabase.Info": dbinfo("logon"), "WorldDatabase.Info": dbinfo("world"),
        "CharacterDatabase.Info": dbinfo("char"), "LogsDatabase.Info": dbinfo("logs"),
        "WorldServerPort": "8190", "BindIP": '"127.0.0.1"', "LogsDir": f'"{run_dir / "logs"}"',
        "PidFile": '""', "Console.Enable": "0", "MaxCoreStuckTime": "0",
        # The copies already carry every applied migration; the updater would also create folders.
        "Database.AutoUpdate.Enabled": "0",
        "MapUpdate.ObjectsUpdate.MaxThreads": "1", "MapUpdate.VisibilityUpdate.MaxThreads": "1",
        "MapUpdate.Continents.MTCells.Threads": "1", "Continents.MotionUpdate.Threads": "1",
        "MapUpdate.Instanced.UpdateThreads": "1", "AsyncTasks.Threads": "1",
        "Deterministic.Enable": "0" if args.command == "serve" else "1", "Deterministic.Seed": str(args.seed),
        "Deterministic.MaxTicks": str(args.ticks), "Deterministic.TraceFile": f'"{run_dir / "trace.txt"}"',
        "Deterministic.TraceDetail": "1" if args.detail else "0",
        "Deterministic.PacketDumpAccount": str(getattr(args, "dump", 0)),
        "Deterministic.TableDump": f'"{run_dir / "tables"}"' if getattr(args, "tables", False) else '""',
    })
    write_config(LIVE_ETC / "aiplayerbot.conf", etc / "aiplayerbot.conf", {
        "AiPlayerbot.MinRandomBots": str(args.bots), "AiPlayerbot.MaxRandomBots": str(args.bots),
        "AiPlayerbot.RandomBotAutologin": "1" if args.bots else "0",
        # Bot-only runs have no real player to wait for.
        "AiPlayerbot.RandomBotLoginWithPlayer": "0",
        "AiPlayerbot.Observability": "0", "AiPlayerbot.ObservabilityAutoStart": "0",
    })
    write_config(LIVE_ETC / "modules" / "tortoise_bots.conf", etc / "modules" / "tortoise_bots.conf", {})
    write_config(LIVE_ETC / "modules" / "mod-azeroth-voices.conf", etc / "modules" / "mod-azeroth-voices.conf",
                 {"AzerothVoices.Enable": "0"})


def run(args):
    """@brief Restores the snapshot, configures and runs one deterministic server, then reports the trace."""
    run_dir = RUN_ROOT / args.name
    run_dir.mkdir(parents=True, exist_ok=True)
    if getattr(args, "tables", False):
        (run_dir / "tables").mkdir(exist_ok=True)
    restore(args.snapshot)
    configure(run_dir, args)
    start = time.time()
    with open(run_dir / "stdout.log", "wb") as out:
        # ASLR off: containers ordered by address then iterate the same way on every run.
        result = subprocess.run(["setarch", "-R", str(BINARY), "-c", str(run_dir / "etc" / "mangosd.conf")],
                                cwd=run_dir, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                                timeout=args.timeout)
    trace = run_dir / "trace.txt"
    ticks = sum(1 for line in open(trace) if line.startswith("T ")) if trace.exists() else 0
    print(f"{args.name}: exit {result.returncode}, {time.time() - start:.0f} s, trace {trace} ({ticks} map lines)")
    return result.returncode


def serve(args):
    """@brief Starts the oracle in normal mode in the background; waits until the world port answers."""
    import socket
    run_dir = RUN_ROOT / args.name
    run_dir.mkdir(parents=True, exist_ok=True)
    if not args.no_restore:
        restore(args.snapshot)
    configure(run_dir, args)
    out = open(run_dir / "stdout.log", "wb")
    proc = subprocess.Popen([str(BINARY), "-c", str(run_dir / "etc" / "mangosd.conf")], cwd=run_dir,
                            stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, start_new_session=True)
    (run_dir / "mangosd.pid").write_text(str(proc.pid))
    deadline = time.time() + args.timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            print(f"{args.name}: mangosd exited with {proc.returncode}, see {run_dir / 'stdout.log'}")
            return 1
        try:
            socket.create_connection(("127.0.0.1", 8190), timeout=1).close()
            print(f"{args.name}: mangosd pid {proc.pid} ready on 127.0.0.1:8190")
            return 0
        except OSError:
            time.sleep(2)
    print(f"{args.name}: mangosd not ready after {args.timeout} s")
    return 1


def stop(args):
    """@brief Stops a server started with serve and waits for it to exit."""
    pid_file = RUN_ROOT / args.name / "mangosd.pid"
    if not pid_file.exists():
        print(f"{args.name}: not running")
        return 0
    pid = int(pid_file.read_text())
    try:
        os.kill(pid, 15)
        for _ in range(120):
            os.kill(pid, 0)
            time.sleep(0.5)
        os.kill(pid, 9)
    except ProcessLookupError:
        pass
    pid_file.unlink()
    print(f"{args.name}: stopped")
    return 0


def main():
    """@brief Command-line entry point."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    snap = sub.add_parser("snapshot")
    snap.add_argument("name")
    r = sub.add_parser("run")
    r.add_argument("name")
    r.add_argument("--bots", type=int, default=0)
    r.add_argument("--ticks", type=int, default=600)
    r.add_argument("--seed", type=int, default=1)
    r.add_argument("--detail", action="store_true")
    r.add_argument("--dump", type=int, default=0, help="account whose packets are dumped to trace.txt.packets")
    r.add_argument("--snapshot", default="base")
    r.add_argument("--tables", action="store_true", help="write table dumps to <run>/tables after world load")
    r.add_argument("--timeout", type=int, default=3600)
    sv = sub.add_parser("serve")
    sv.add_argument("name")
    sv.add_argument("--bots", type=int, default=0)
    sv.add_argument("--seed", type=int, default=1)
    sv.add_argument("--snapshot", default="base")
    sv.add_argument("--no-restore", action="store_true")
    sv.add_argument("--timeout", type=int, default=600)
    sv.set_defaults(ticks=0, detail=False)
    rs = sub.add_parser("restore", help="restore a snapshot into the twrs_* copies (state a run started from)")
    rs.add_argument("name", nargs="?", default="base")
    st = sub.add_parser("stop")
    st.add_argument("name")
    args = parser.parse_args()
    if args.command == "restore":
        return restore(args.name)
    if args.command == "snapshot":
        snapshot(args.name)
        return 0
    if args.command == "serve":
        return serve(args)
    if args.command == "stop":
        return stop(args)
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
