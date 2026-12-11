"""
@brief Copies AuraScript structs out of a scripts/spells/*.cpp file, keeping only their proc hooks (OnProc,
OnCheckProc), static helpers and data members verbatim, so script_kat compiles the original hook bodies against stub classes.
Usage: extract_hooks.py FILE STRUCT[:mode[+mode]] [...] > out.cpp (":apply" also keeps OnBeforeApply / OnAfterApply,
":regen" OnManaRegenCalculate, ":periodic" OnAuraInit and the periodic tick hooks,
":pdamage" the periodic damage amount and after-deal hooks, ":trigger" OnPeriodicTrigger, ":value" OnAuraValueCalculate, ":absorb" OnAbsorb)
"""
import re
import sys

HOOKS = ("OnProc(", "OnCheckProc(")
# Non-static members the hooks call (Whispers of Aln releases its damage from OnProc).
HELPERS = ("void Release(",)


def skip(text, i):
    """@brief Index after a comment or string literal starting at i, or None."""
    if text.startswith("//", i):
        return text.index("\n", i)
    if text.startswith("/*", i):
        return text.index("*/", i) + 2
    if text[i] in "\"'":
        j = i + 1
        while text[j] != text[i]:
            j += 2 if text[j] == "\\" else 1
        return j + 1
    return None


def members(text, start):
    """@brief The top-level member texts of the struct body opening at text[start] == '{', and the end index."""
    out = []
    depth = 0
    seg = start + 1
    i = start
    while True:
        j = skip(text, i)
        if j is not None:
            i = j
            continue
        c = text[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return out, i
            if depth == 1:
                out.append(text[seg : i + 1])
                seg = i + 1
        elif c == ";" and depth == 1:
            out.append(text[seg : i + 1])
            seg = i + 1
        elif c == ":" and depth == 1 and re.search(r"(public|private|protected)\s*$", text[seg:i]):
            out.append(text[seg : i + 1])
            seg = i + 1
        i += 1


def main():
    path = sys.argv[1]
    text = open(path, encoding="utf-8", errors="replace").read()
    for arg in sys.argv[2:]:
        name, _, extra = arg.partition(":")
        modes = extra.split("+")
        hooks = HOOKS + (("OnBeforeApply(", "OnAfterApply(") if "apply" in modes else ())
        hooks += ("OnManaRegenCalculate(",) if "regen" in modes else ()
        hooks += ("OnAuraInit(", "OnPeriodicTick(", "OnPeriodicDummy(", "OnPeriodicTickEnd(", "OnPeriodicCalculateAmount(") \
            if "periodic" in modes else ()
        hooks += ("OnPeriodicDamageCalculateAmount(", "OnPeriodicDamageAfterDeal(") if "pdamage" in modes else ()
        hooks += ("OnPeriodicTrigger(",) if "trigger" in modes else ()
        hooks += ("OnAuraValueCalculate(",) if "value" in modes else ()
        hooks += ("OnAbsorb(",) if "absorb" in modes else ()
        m = re.search(rf"^struct {name} : public AuraScript\s*\n", text, re.M)
        if not m:
            sys.exit(f"extract_hooks: struct {name} not found")
        body, _ = members(text, text.index("{", m.end() - 1))
        print(f"// {path}: {name} (proc hooks)")
        print(f"struct {name} : public AuraScript\n{{")
        for b in body:
            s = b.strip()
            if not s:
                continue
            is_method = "(" in s.split("{")[0] and s.endswith("}")
            # Static member functions are the hooks' own pure helpers (GetRepentAura).
            if not is_method or s.startswith("static ") or any(h in s.split("{")[0] for h in hooks + HELPERS):
                print("    " + s)
        print("};\n")


main()
