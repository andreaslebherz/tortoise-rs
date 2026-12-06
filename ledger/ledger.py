#!/usr/bin/env python3
"""
@brief Port ledger: every C++ file of the server, its size, milestone and port status.

Reads ledger/status.txt (patterns) and the C++ trees, writes ledger/ledger.json and prints a summary per
milestone. Run: python3 -I ledger/ledger.py [path-to-core]
"""

import fnmatch
import json
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
CORE = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / "tortoise-wow/oracle/core"
ROOTS = ["src/game", "src/shared", "src/framework", "src/mangosd", "src/realmd", "src/scripts",
         "modules/TortoiseBots/ai", "modules/TortoiseBots/runtime", "modules/TortoiseBots/commands",
         "modules/TortoiseBots/host", "modules/mod-twow-azeroth-voices/src"]
SUFFIXES = {".cpp", ".h", ".hpp", ".c"}

# Milestone by path prefix, most specific first (from the plan).
MILESTONES = [
    ("src/realmd", "M1"), ("src/shared/Auth", "M1"), ("src/shared/Config", "M1"),
    ("src/game/Protocol", "M2"), ("src/framework/Network", "M2"), ("src/game/PacketBroadcast", "M2"),
    ("src/game/Objects/Update", "M2"),
    ("src/shared/Database", "M3"), ("src/game/Database", "M3"), ("src/game/vmap", "M3"),
    ("src/game/Maps/GridMap", "M3"), ("src/game/Maps/MoveMap", "M3"), ("src/game/Maps/PathFinder", "M3"),
    ("src/game/ObjectMgr", "M3"), ("src/game/SQLStorages", "M3"), ("src/game/Conditions", "M3"),
    ("src/framework", "M4"), ("src/game/Maps", "M4"), ("src/game/Objects/Object", "M4"),
    ("src/game/World", "M4"), ("src/mangosd", "M4"), ("src/game/ObjectAccessor", "M4"), ("src/shared", "M4"),
    ("src/game/Spells", "M5"), ("src/game/Objects/Unit", "M5"), ("src/game/Objects/Creature", "M5"),
    ("src/game/Objects/Pet", "M5"), ("src/game/Objects/Totem", "M5"), ("src/game/Objects/TemporarySummon", "M5"),
    ("src/game/Objects/DynamicObject", "M5"), ("src/game/AI", "M5"), ("src/game/Movement", "M5"),
    ("src/game/Threat", "M5"), ("src/game/LootMgr", "M5"), ("src/game/StatSystem", "M5"),
    ("src/game/UnitAuraProcHandler", "M5"),
    ("src/game/Battlegrounds", "M7"), ("src/game/OutdoorPvP", "M7"), ("src/game/Transports", "M7"),
    ("src/game/GameEventMgr", "M7"), ("src/game/HardcodedEvents", "M7"), ("src/game/ScriptMgr", "M7"),
    ("src/scripts", "M7"),
    ("modules/TortoiseBots", "M8"), ("modules/mod-twow-azeroth-voices", "M9"),
    ("src/game", "M6"),
]


def load_patterns():
    """@brief Reads (pattern, status, rust, note) rows from status.txt."""
    rows = []
    for line in (HERE / "status.txt").read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        parts = line.split(None, 3)
        rows.append((parts[0], parts[1], parts[2], parts[3] if len(parts) > 3 else ""))
    return rows


def main():
    """@brief Builds the ledger and prints lines per milestone and status."""
    patterns = load_patterns()
    files = []
    for root in ROOTS:
        for path in sorted((CORE / root).rglob("*")):
            if path.suffix not in SUFFIXES or not path.is_file():
                continue
            rel = path.relative_to(CORE).as_posix()
            lines = sum(1 for _ in path.open(errors="replace"))
            milestone = next((m for prefix, m in MILESTONES if rel.startswith(prefix)), "M6")
            status, rust, note = "todo", "", ""
            for pattern, st, rs, nt in patterns:
                if fnmatch.fnmatch(rel, pattern):
                    status, rust, note = st, rs, nt
                    break
            files.append({"path": rel, "lines": lines, "milestone": milestone, "status": status,
                          "rust": rust, "note": note})
    (HERE / "ledger.json").write_text(json.dumps(files, indent=0))
    table = defaultdict(lambda: defaultdict(int))
    for f in files:
        table[f["milestone"]][f["status"]] += f["lines"]
    statuses = ["parity", "ported", "partial", "todo", "dropped"]
    print(f"{'':4} " + " ".join(f"{s:>9}" for s in statuses))
    for m in sorted(table):
        print(f"{m:4} " + " ".join(f"{table[m][s]:9}" for s in statuses))
    total = {s: sum(table[m][s] for m in table) for s in statuses}
    print("all  " + " ".join(f"{total[s]:9}" for s in statuses))
    print(f"{len(files)} files")


if __name__ == "__main__":
    main()
