"""
@brief Copies function definitions verbatim out of reference C++ sources, so formula harnesses (L1) compile the
original code against stub classes. Usage: extract_functions.py FILE 'signature prefix' [...] > out.cpp
A signature prefix is the text a definition line starts with, e.g. 'float Unit::GetUnitDodgeChance('.
"""
import sys


def extract(text, prefix):
    """@brief The definition starting at a line beginning with prefix, through its matching closing brace."""
    start = None
    pos = 0
    for line in text.splitlines(keepends=True):
        if line.startswith(prefix):
            start = pos
            break
        pos += len(line)
    if start is None:
        sys.exit(f"extract_functions: '{prefix}' not found")
    depth = 0
    i = text.index("{", start)
    while True:
        c = text[i]
        if c == "/" and text[i + 1] == "/":
            i = text.index("\n", i)
            continue
        if c == "/" and text[i + 1] == "*":
            i = text.index("*/", i) + 2
            continue
        if c in "\"'":
            j = i + 1
            while text[j] != c:
                j += 2 if text[j] == "\\" else 1
            i = j + 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return text[start : i + 1]
        i += 1


def main():
    path = sys.argv[1]
    text = open(path, encoding="utf-8", errors="replace").read()
    for prefix in sys.argv[2:]:
        print(f"// {path}: {prefix}")
        print(extract(text, prefix))
        print()


main()
