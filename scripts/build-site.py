#!/usr/bin/env python3
"""Build the PrzmTerm website (GitHub Pages) from this repository.

site/ holds the hand-written parts: the home page (index.html), the 404
page, the fonts, icons and social image, and the wiki's page template.
This script copies them to the output folder, writes the version, date and
notes of the newest release (from Cargo.toml and CHANGELOG.md) into the
home page so it is right without JavaScript, and turns README.md (the
install part), docs/GUIDE.md, docs/CONFIG.md, docs/SCRIPTING.md,
docs/VERSIONING.md and ROADMAP.md into wiki pages with a page menu, a table
of contents and a search index. Run it from the repository root:

    pip install markdown-it-py pygments
    python3 scripts/build-site.py            # writes _site/
    open _site/index.html                    # or serve _site/ to try it

The Pages workflow (.github/workflows/pages.yml) runs it on every push to
main, so the site always matches the code and the docs.
"""

import argparse
import datetime
import html
import json
import posixpath
import re
import shutil
import sys
from pathlib import Path

from markdown_it import MarkdownIt
from pygments import highlight
from pygments.formatters import HtmlFormatter
from pygments.lexers import get_lexer_by_name
from pygments.util import ClassNotFound

REPO = "rodrigoprazim/przmterm"
GH = f"https://github.com/{REPO}"
SITE = "https://rodrigoprazim.github.io/przmterm/"
BLOB = f"{GH}/blob/main/"

# (output file, source file, English title, Portuguese title, short description)
PAGES = [
    ("index.html", "README.md", "Getting started", "Primeiros passos",
     "Install PrzmTerm, build it from source and make your first connection."),
    ("guide.html", "docs/GUIDE.md", "User guide", "Guia do usuário",
     "How to use PrzmTerm, task by task."),
    ("config.html", "docs/CONFIG.md", "Configuration", "Configuração",
     "Every settings file and key, and what stays compatible from 1.0 on."),
    ("scripting.html", "docs/SCRIPTING.md", "Scripting", "Scripts",
     "Everything a Rhai script can do, with examples."),
    ("versioning.html", "docs/VERSIONING.md", "Versions and releases", "Versões e releases",
     "Version numbers, updates in the app, signing and the release procedure."),
    ("roadmap.html", "ROADMAP.md", "Roadmap", "Roadmap",
     "What each version brought, and what comes after 1.0."),
]
SOURCE_TO_PAGE = {src: out for out, src, *_ in PAGES}


# --------------------------------------------------------------------------
# Markdown sources
# --------------------------------------------------------------------------

def load_source(root: Path, src: str) -> str:
    text = (root / src).read_text(encoding="utf-8")
    if src == "README.md":
        return readme_to_getting_started(text)
    return strip_inline_toc(text)


def readme_to_getting_started(text: str) -> str:
    """Keep the README's description, Install, Build and Using PrzmTerm."""
    intro = ""
    head = re.split(r"(?m)^## ", text, maxsplit=1)[0]
    for para in re.split(r"\n\s*\n", head):
        para = para.strip()
        if para and not para.startswith(("#", "[![", ">")):
            intro = para
            break
    keep = []
    for section in re.split(r"(?m)^(?=## )", text):
        title = section.splitlines()[0][3:].strip() if section.startswith("## ") else ""
        if title in ("Install", "Build", "Using PrzmTerm"):
            keep.append(section.rstrip() + "\n")
    return "# Getting started\n\n" + intro + "\n\n" + "\n".join(keep)


def strip_inline_toc(text: str) -> str:
    """Drop the list of in-page links the docs open with: the wiki has its own."""
    lines = text.splitlines()
    out, before_h2 = [], True
    for line in lines:
        if line.startswith("## "):
            before_h2 = False
        if before_h2 and re.match(r"^\s*- \[.*\]\(#[^)]*\)\s*$", line):
            continue
        out.append(line)
    return "\n".join(out) + "\n"


# --------------------------------------------------------------------------
# Rendering
# --------------------------------------------------------------------------

def slugify(text: str) -> str:
    """GitHub's heading anchors, so links written for GitHub keep working."""
    s = text.strip().lower()
    s = re.sub(r"[^\w\- ]", "", s, flags=re.UNICODE)
    return s.replace(" ", "-")


def inline_text(token) -> str:
    parts = []
    for child in token.children or []:
        if child.type in ("text", "code_inline"):
            parts.append(child.content)
        elif child.type in ("softbreak", "hardbreak"):
            parts.append(" ")
    return "".join(parts)


def rewrite_href(href: str, src: str) -> str:
    if not href or re.match(r"^(https?:|mailto:|#)", href):
        return href
    path, _, frag = href.partition("#")
    base = posixpath.dirname(src)
    resolved = posixpath.normpath(posixpath.join(base, path)) if path else src
    if resolved in SOURCE_TO_PAGE:
        target = SOURCE_TO_PAGE[resolved]
    else:
        target = BLOB + resolved + ("/" if path.endswith("/") else "")
    return target + ("#" + frag if frag else "")


FORMATTER = HtmlFormatter(nowrap=True)
LEXER_ALIASES = {"sh": "bash", "shell": "bash", "console": "bash", "rhai": "rust", "ps1": "powershell"}


def render_fence(content: str, info: str) -> str:
    lang = (info or "").strip().split()[0] if info else ""
    body = html.escape(content)
    if lang and lang not in ("text", "txt"):
        try:
            lexer = get_lexer_by_name(LEXER_ALIASES.get(lang, lang))
            body = highlight(content, lexer, FORMATTER)
        except ClassNotFound:
            pass
    label = f'<span class="lang">{html.escape(lang)}</span>' if lang else ""
    return (f'<div class="codeblock">{label}<button class="copy" type="button" data-i18n="copy">Copy</button>'
            f'<pre><code>{body.rstrip()}</code></pre></div>\n')


def make_md() -> MarkdownIt:
    md = MarkdownIt("commonmark", {"html": False, "linkify": False, "typographer": False}).enable("table")

    def fence(self, tokens, idx, options, env):
        t = tokens[idx]
        return render_fence(t.content, t.info)

    def code_block(self, tokens, idx, options, env):
        return render_fence(tokens[idx].content, "")

    def table_open(self, tokens, idx, options, env):
        return '<div class="table"><table>\n'

    def table_close(self, tokens, idx, options, env):
        return "</table></div>\n"

    def heading_open(self, tokens, idx, options, env):
        t = tokens[idx]
        hid = t.attrGet("id")
        return f'<{t.tag} id="{hid}">' if hid else f"<{t.tag}>"

    def heading_close(self, tokens, idx, options, env):
        open_t = tokens[idx - 2]
        hid = open_t.attrGet("id")
        anchor = f'<a class="anchor" href="#{hid}" aria-label="Link to this section">#</a>' if hid and open_t.tag != "h1" else ""
        return f"{anchor}</{tokens[idx].tag}>\n"

    md.add_render_rule("fence", fence)
    md.add_render_rule("code_block", code_block)
    md.add_render_rule("table_open", table_open)
    md.add_render_rule("table_close", table_close)
    md.add_render_rule("heading_open", heading_open)
    md.add_render_rule("heading_close", heading_close)
    return md


def render_page(md: MarkdownIt, text: str, src: str, out: str):
    tokens = md.parse(text)
    used, toc, sections = {}, [], []
    title = None
    current = None

    for i, t in enumerate(tokens):
        if t.type == "heading_open":
            label = inline_text(tokens[i + 1])
            slug = slugify(label) or "section"
            n = used.get(slug, 0)
            used[slug] = n + 1
            hid = slug if n == 0 else f"{slug}-{n}"
            t.attrSet("id", hid)
            if t.tag == "h1" and title is None:
                title = label
            if t.tag in ("h2", "h3"):
                toc.append((t.tag, label, hid))
                current = {"h": label, "a": hid, "lvl": t.tag, "x": []}
                sections.append(current)
            continue
        if t.type == "inline":
            for child in t.children or []:
                if child.type == "link_open":
                    child.attrSet("href", rewrite_href(child.attrGet("href"), src))
                    if (child.attrGet("href") or "").startswith("http"):
                        child.attrSet("rel", "noopener")
            if current is not None and tokens[i - 1].type != "heading_open":
                current["x"].append(inline_text(t))
        elif t.type in ("fence", "code_block") and current is not None:
            current["x"].append(t.content[:300])

    # in-page links to sections this page does not have (README parts left out)
    ids = {v for _, _, v in toc}
    for t in tokens:
        if t.type == "inline":
            for child in t.children or []:
                href = child.attrGet("href") if child.type == "link_open" else None
                if href and href.startswith("#") and href[1:] not in ids and out == "index.html":
                    child.attrSet("href", BLOB + "README.md" + href)

    body = md.renderer.render(tokens, md.options, {})
    index = [{"p": out, "h": s["h"], "a": s["a"], "x": re.sub(r"\s+", " ", " ".join(s["x"])).strip()[:1600]}
             for s in sections]
    return title or out, body, toc, index



# --------------------------------------------------------------------------
# The home page: the newest release, baked in
# --------------------------------------------------------------------------

def newest_release(root: Path) -> dict:
    """The version in Cargo.toml, and its date and notes from CHANGELOG.md."""
    cargo = (root / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo)
    ver = m.group(1) if m else "0.0.0"
    date, notes = "", ""
    log = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    m = re.search(r"(?ms)^## \[" + re.escape(ver) + r"\] - (\S+)\s*\n(.*?)(?=^## \[|\Z)", log)
    if m:
        date, notes = m.group(1), m.group(2).strip()
    return {"tag": "v" + ver, "ver": ver, "date": date, "pre": "-" in ver or ver.startswith("0."), "notes": notes}


def render_home(src: Path, dst: Path, rel: dict) -> None:
    page = src.read_text(encoding="utf-8")
    data = json.dumps(rel, ensure_ascii=False).replace("</", "<\\/")
    page = re.sub(r'(<script type="application/json" id="release-data">).*?(</script>)',
                  lambda m: m.group(1) + data + m.group(2), page, count=1, flags=re.S)
    page = re.sub(r'("softwareVersion":")[^"]*(")', lambda m: m.group(1) + rel["ver"] + m.group(2), page, count=1)
    page = re.sub(r'(data-ver[^>]*>)v[^<]*(<)', lambda m: m.group(1) + rel["tag"] + m.group(2), page)
    dst.write_text(page, encoding="utf-8")


def write_sitemap(out_dir: Path) -> None:
    today = datetime.date.today().isoformat()
    urls = [SITE] + [SITE + "wiki/" + (o if o != "index.html" else "") for o, *_ in PAGES]
    body = "".join(f"  <url><loc>{html.escape(u)}</loc><lastmod>{today}</lastmod></url>\n" for u in urls)
    (out_dir / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' + body + "</urlset>\n",
        encoding="utf-8")

# --------------------------------------------------------------------------
# Page template
# --------------------------------------------------------------------------

def page_html(template: str, pages_nav: str, out: str, src: str, en: str, pt: str, desc: str,
              body: str, toc, prev_next: str) -> str:
    toc_html = "\n".join(
        f'<li class="{lvl}"><a href="#{hid}">{html.escape(label)}</a></li>' for lvl, label, hid in toc)
    return (template
            .replace("{{TITLE}}", html.escape(en))
            .replace("{{TITLE_PT}}", html.escape(pt))
            .replace("{{DESC}}", html.escape(desc))
            .replace("{{NAV}}", pages_nav)
            .replace("{{BODY}}", body)
            .replace("{{TOC}}", toc_html)
            .replace("{{EDIT}}", f"{GH}/edit/main/{src}")
            .replace("{{SOURCE}}", html.escape(src))
            .replace("{{PREVNEXT}}", prev_next))


def build(root: Path, out_dir: Path) -> None:
    template = (root / "site" / "wiki-template.html").read_text(encoding="utf-8")
    wiki = out_dir / "wiki"
    wiki.mkdir(parents=True, exist_ok=True)
    md = make_md()

    rendered = []
    search = []
    for out, src, en, pt, desc in PAGES:
        _, body, toc, index = render_page(md, load_source(root, src), src, out)
        for item in index:
            item["t"] = en
        search.extend(index)
        rendered.append((out, src, en, pt, desc, body, toc))

    for n, (out, src, en, pt, desc, body, toc) in enumerate(rendered):
        nav = []
        for o, _s, e, p, *_rest in rendered:
            cur = ' aria-current="page"' if o == out else ""
            sub = ""
            if o == out:
                h2 = [(l, h) for lvl, l, h in toc if lvl == "h2"]
                sub = "<ul>" + "".join(f'<li><a href="#{h}">{html.escape(l)}</a></li>' for l, h in h2) + "</ul>"
            nav.append(f'<li><a href="{o}"{cur} data-en="{html.escape(e)}" data-pt="{html.escape(p)}">{html.escape(e)}</a>{sub}</li>')
        pn = []
        if n > 0:
            o, _s, e, p = rendered[n - 1][:4]
            pn.append(f'<a class="pn prev" href="{o}"><span data-i18n="prev">Previous</span><b data-en="{html.escape(e)}" data-pt="{html.escape(p)}">{html.escape(e)}</b></a>')
        if n < len(rendered) - 1:
            o, _s, e, p = rendered[n + 1][:4]
            pn.append(f'<a class="pn next" href="{o}"><span data-i18n="next">Next</span><b data-en="{html.escape(e)}" data-pt="{html.escape(p)}">{html.escape(e)}</b></a>')
        page = page_html(template, "\n".join(nav), out, src, en, pt, desc, body, toc, "".join(pn))
        (wiki / out).write_text(page, encoding="utf-8")

    (wiki / "search-index.js").write_text(
        "window.WIKI_INDEX=" + json.dumps(search, ensure_ascii=False, separators=(",", ":")) + ";\n",
        encoding="utf-8")
    print(f"wiki: {len(rendered)} pages, {len(search)} sections -> {wiki}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=".", help="repository root (default: .)")
    ap.add_argument("--out", default="_site", help="output folder (default: _site)")
    args = ap.parse_args()
    root = Path(args.root).resolve()
    out = Path(args.out)
    if not out.is_absolute():
        out = root / out
    site = root / "site"
    if out.resolve() == site.resolve() or root.resolve().is_relative_to(out.resolve()):
        sys.exit("build-site: --out must be a folder of its own, not site/ or the repository")
    if out.exists():
        shutil.rmtree(out)
    shutil.copytree(site, out, ignore=shutil.ignore_patterns("wiki-template.html", "wiki", ".DS_Store"))
    rel = newest_release(root)
    render_home(site / "index.html", out / "index.html", rel)
    build(root, out)
    write_sitemap(out)
    print(f"home: {rel['tag']} ({rel['date'] or 'no date in CHANGELOG.md'}) -> {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
