"""Check the rendered mdBook for unprocessed math and missing offline assets."""

from pathlib import Path
import re
import sys


def check(root):
    # mdbook-katex can warn and keep the TeX when a formula fails to render.
    inline = display = 0
    sheets = set()
    for page in root.rglob("*.html"):
        html = page.read_text(encoding="utf-8")
        prose = re.sub(r"<(code|pre|script|math)\b.*?</\1>", "", html, flags=re.S)
        if re.search(r"\\[\[(]", prose) or 'class="katex-error"' in html:
            raise SystemExit(f"{page}: unrendered math")
        if re.search(r'<(?:link|script)\b[^>]+(?:href|src)="(?:https?:)?//[^"]*(?:katex|mathjax)', html, re.I):
            raise SystemExit(f"{page}: remote math dependency")
        count = html.count('class="katex"')
        if not count:
            continue
        if count != html.count('class="katex-html"') or count != html.count('<math '):
            raise SystemExit(f"{page}: expected both HTML and MathML for every formula")
        blocks = html.count('class="katex-display"')
        inline += count - blocks
        display += blocks
        links = re.findall(r'<link rel="stylesheet" href="([^"]*theme/katex[^"]*\.css)"', html)
        if len(links) != 1:
            raise SystemExit(f"{page}: expected a local KaTeX stylesheet")
        sheets.add((page.parent / links[0]).resolve())

    if not inline or not display:
        raise SystemExit("Expected both inline and display math")
    for sheet in sheets:
        if not sheet.is_relative_to(root):
            raise SystemExit(f"{sheet}: stylesheet outside the book")
        fonts = re.findall(r"url\(([^)]+)\)", sheet.read_text(encoding="utf-8"))
        if len(set(fonts)) != 20:
            raise SystemExit(f"{sheet}: expected all 20 KaTeX fonts")
        for url in fonts:
            font = (sheet.parent / url).resolve()
            if not font.is_relative_to(root) or not font.read_bytes().startswith(b"wOF2"):
                raise SystemExit(f"{font}: expected a local WOFF2 font")
    print("Verified inline and display math, MathML and bundled KaTeX fonts.")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve())
