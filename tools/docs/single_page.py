"""
@brief Folds the built mdBook (target/docs, from tools/docs/build.sh) into one self-contained page,
target/docs-single/index.html, for reading where localhost:3000 is out of reach (phone, remote session).
One section per book page, in sidebar order, shown one at a time by #name. Usage: single_page.py
"""
import html
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BOOK = os.path.join(ROOT, "target", "docs")
SRC = os.path.join(ROOT, "target", "docs-src", "SUMMARY.md")
OUT = os.path.join(ROOT, "target", "docs-single")


def slug(path):
    """@brief The #name of a book page: its file name without extension."""
    return re.sub(r"[^A-Za-z0-9-]", "-", os.path.splitext(os.path.basename(path))[0])


def main_html(path):
    """@brief The page body mdBook rendered, with headings unwrapped and book links turned into #names."""
    text = open(os.path.join(BOOK, path), encoding="utf-8").read()
    body = text[text.index("<main>") + 6 : text.index("</main>")]
    body = re.sub(r'<a class="header" href="[^"]*">(.*?)</a>', r"\1", body, flags=re.S)
    body = re.sub(r'\sid="[^"]*"', "", body)
    body = re.sub(r'href="(?:\.\./)?(?:[\w-]+/)?([\w-]+)\.(?:html|md)(?:#[^"]*)?"', lambda m: f'href="#{slug(m.group(1))}"', body)
    return body.strip()


def main():
    groups, current = [], None
    for line in open(SRC, encoding="utf-8"):
        line = line.rstrip()
        if line.startswith("# ") and line != "# Summary":
            current = (line[2:], [])
            groups.append(current)
        m = re.match(r"-? ?\[(.*)\]\((.*)\.md\)", line)
        if m:
            if current is None:
                current = ("Start", [])
                groups.append(current)
            current[1].append((m.group(1), m.group(2) + ".html"))
    nav, sections = [], []
    for name, pages in groups:
        nav.append(f'<p class="grp">{html.escape(name)}</p>')
        for title, path in pages:
            s = slug(path)
            nav.append(f'<a href="#{s}">{html.escape(title)}</a>')
            sections.append(f'<section id="{s}" hidden>{main_html(path)}</section>')
    page = open(os.path.join(ROOT, "tools", "docs", "single_page.html"), encoding="utf-8").read()
    page = page.replace("<!--NAV-->", "\n".join(nav)).replace("<!--SECTIONS-->", "\n".join(sections))
    os.makedirs(OUT, exist_ok=True)
    open(os.path.join(OUT, "index.html"), "w", encoding="utf-8").write(page)
    print(os.path.join(OUT, "index.html"))


main()
