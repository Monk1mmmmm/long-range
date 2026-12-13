#!/usr/bin/env python3
"""Builds the game's website (GitHub Pages) from the game data and site/ into _site/.

    python3 tools/build_site.py [--out DIR] [--offline]

Standard library only, so it runs on a bare CI machine. Reads:
  assets/data/factions/*.json, assets/data/rules.json, assets/lang/{en,uk}.json  (unit wiki, mechanics)
  site/content/strings.json                      (interface texts of the site, per language)
  site/content/<lang>/commands.md, guides/*.md, home.md   (hand-written pages, Markdown subset below)
  CHANGELOG.md
  site/static/**                                 (CSS, JS, fonts, vendored three.js), copied as is
  site/clips/<demo id>.webm|.mp4                 (optional gameplay clips shown next to a demo)
The latest GitHub release (version, archive URLs, sizes) is asked from the GitHub API at build time
(GITHUB_TOKEN used when set); --offline or a failed request falls back to the releases/latest page,
and the page itself asks the API again in the browser.

Markdown subset: front matter (--- title/summary ---), ##/### headings ("{#id key=value}" after the
text sets the anchor and attributes), paragraphs, - and 1. lists, pipe tables, > tips, ``` code,
`code`, **bold**, *italic*, [links](url), ![images](src). Directives: {{unit:ID}}, {{key:Ctrl+K}},
{{demo:ID}} (own line), {{keys:DEFAULT|FAF}} (own line, commands page).
"""
import html
import json
import os
import re
import shutil
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
ASSETS = ROOT / "assets"
REPO = os.environ.get("GITHUB_REPOSITORY", "Monk1mmmmm/long-range")
LANGS = ["en", "uk"]
DEMOS = [
    "line-spread", "attack-move", "patrol", "ground-fire", "area-shelling", "reclaim-area", "revive-area",
    "load-unload", "terraform", "queue", "assist", "pump-area", "build-row", "ferry", "ferry-point", "move-in-step",
    "fieldworks-line", "counter-battery", "radar-los", "armor-angle", "spotting",
]

esc = html.escape


def load_json(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


# ---------------------------------------------------------------- data

class Data:
    def __init__(self):
        self.rules = load_json(ASSETS / "data/rules.json")
        self.lang = {l: load_json(ASSETS / f"lang/{l}.json") for l in LANGS}
        self.strings = load_json(SITE / "content/strings.json")
        self.units, self.civilian, self.factions = [], [], []
        for f in sorted((ASSETS / "data/factions").glob("*.json")):
            fac = load_json(f)
            for u in fac["units"]:
                u["_fac"] = fac["id"]
            if fac.get("playable"):
                self.units.extend(fac["units"])
                self.factions.append(fac)
            else:
                self.civilian.extend(fac["units"])
        # Coalition (the mod's roster) first, the others in file order
        self.factions.sort(key=lambda f: f["id"] != "coalition")
        self.by_id = {u["id"]: u for u in self.units + self.civilian}
        self.upgraded_from = {}
        for u in self.units:
            if u.get("upgrade"):
                self.upgraded_from[u["upgrade"]] = u["id"]
        self.spawned_by = {}
        for u in self.units:
            for key in ("drone", "decoys"):
                if u.get(key):
                    self.spawned_by[u[key]["unit"]] = u["id"]

    def s(self, lang, key, *args):
        """Site interface text."""
        t = self.strings[lang].get(key) or self.strings["en"].get(key) or key
        return t.format(*args) if args else t

    def data_text(self, lang, path, data_value):
        """Like the game's i18n::data_text: the translation only while the data still says what en.json says."""
        def get(d):
            for k in path.split("."):
                if not isinstance(d, dict) or k not in d:
                    return None
                d = d[k]
            return d if isinstance(d, str) else None
        if get(self.lang["en"]) != data_value:
            return data_value
        return get(self.lang[lang]) or data_value

    def name(self, lang, u):
        return self.data_text(lang, f"units.{u['id']}.name", u["name"])

    def desc(self, lang, u):
        return self.data_text(lang, f"units.{u['id']}.desc", u.get("desc", ""))

    def weapon_name(self, lang, w):
        return self.data_text(lang, f"weapons.{slug(w['name'])}", w["name"])


def slug(s):
    out = ""
    for c in s.lower():
        if c.isascii() and c.isalnum():
            out += c
        elif out and not out.endswith("_"):
            out += "_"
    return out.rstrip("_")


def move_kind(u):
    return (u.get("move") or {}).get("kind", "none")


def domain(u):
    """Which list a unit is filed under."""
    mv = u.get("move") or {}
    if "infantry" in u.get("categories", []):
        return "infantry"
    if mv.get("naval"):
        return "naval"
    if mv.get("kind") in ("plane", "hover"):
        return "air"
    if mv.get("kind") == "land":
        return "land"
    if u.get("built_by") == "fortification":
        return "fortification"
    return "structure"


DOMAINS = ["land", "infantry", "air", "naval", "structure", "fortification"]

GLYPH_ROLE = {
    "plus": "direct", "dot": "artillery", "arc": "anti_air", "chevron": "missile", "line": "anti_tank",
    "ring": "scout", "wave": "radar", "eng": "builder", "mass": "mass", "bolt": "energy", "store": "storage",
    "cargo": "transport", "scope": "sniper", "land": "factory", "tri": "factory", "ship": "factory",
}


def roles(u):
    out = []
    if u["icon"]["shape"] == "commander":
        out.append("commander")
    for g in u["icon"].get("glyphs", []):
        r = GLYPH_ROLE.get(g)
        if g == "mass" and move_kind(u) != "none":
            r = "reclaim"
        if g == "dot" and move_kind(u) in ("plane", "hover"):
            r = "bomber"
        if r and r not in out:
            out.append(r)
    if u.get("fieldwork") and "fieldwork" not in out:
        out.append("fieldwork")
    return out


def list_order(u):
    return (DOMAINS.index(domain(u)), u["icon"]["shape"] != "commander", u.get("tier", 0), u["cost"]["mass"])


def weapon_dps(w):
    return w["damage"] * w.get("salvo", 1) / max(w["reload"], 1e-6)


def unit_dps(u):
    return sum(weapon_dps(w) for w in u.get("weapons", []) if not w.get("suicide"))


def unit_range(u):
    return max([w["range"] for w in u.get("weapons", [])], default=0)


def fmt(x, nd=1):
    if x is None:
        return ""
    if isinstance(x, float) and not x.is_integer():
        s = f"{x:.{nd}f}".rstrip("0").rstrip(".")
        return s
    x = int(round(x))
    return f"{x:,}".replace(",", " ")


# ---------------------------------------------------------------- markdown

def inline(text, ctx):
    """Inline Markdown on raw text: escapes, then formats. ctx gives directive handlers."""
    codes = []

    def keep_code(m):
        codes.append(f"<code>{esc(m.group(1))}</code>")
        return f"\x00{len(codes) - 1}\x00"

    text = re.sub(r"`([^`]+)`", keep_code, text)
    out = []
    pos = 0
    for m in re.finditer(r"\{\{(\w+):([^}]*)\}\}", text):
        out.append(esc(text[pos:m.start()], quote=False))
        out.append(ctx.directive(m.group(1), m.group(2).strip()))
        pos = m.end()
    out.append(esc(text[pos:], quote=False))
    s = "".join(out)
    s = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)", lambda m: f'<img src="{ctx.url(m.group(2))}" alt="{m.group(1)}">', s)
    s = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: f'<a href="{ctx.url(m.group(2))}">{m.group(1)}</a>', s)
    s = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", s)
    s = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<em>\1</em>", s)
    s = re.sub(r"\x00(\d+)\x00", lambda m: codes[int(m.group(1))], s)
    return s


def anchor(text):
    a = re.sub(r"[^\w\s-]", "", text.lower(), flags=re.U).strip()
    return re.sub(r"[\s_]+", "-", a)


def front_matter(src):
    meta = {}
    if src.startswith("---"):
        end = src.find("\n---", 3)
        for line in src[3:end].strip().splitlines():
            if ":" in line:
                k, v = line.split(":", 1)
                meta[k.strip()] = v.strip()
        src = src[end + 4:]
    return meta, src


def markdown(src, ctx):
    """Returns (html, headings) where headings is [(level, id, text, attrs)]."""
    lines = src.replace("\r\n", "\n").split("\n")
    out, heads = [], []
    i = 0
    para = []

    def flush():
        if para:
            out.append(f"<p>{inline(' '.join(para), ctx)}</p>")
            para.clear()

    while i < len(lines):
        line = lines[i]
        st = line.strip()
        if not st:
            flush()
            i += 1
            continue
        if st.startswith("```"):
            flush()
            j = i + 1
            code = []
            while j < len(lines) and not lines[j].strip().startswith("```"):
                code.append(lines[j])
                j += 1
            out.append(f"<pre><code>{esc(chr(10).join(code))}</code></pre>")
            i = j + 1
            continue
        m = re.match(r"^(#{2,4})\s+(.*?)\s*(\{#([\w-]+)([^}]*)\})?\s*$", st)
        if m:
            flush()
            level = len(m.group(1))
            text = m.group(2)
            hid = m.group(4) or anchor(text)
            attrs = dict(re.findall(r"(\w+)=([\w-]+)", m.group(5) or ""))
            heads.append((level, hid, text, attrs))
            out.append(ctx.heading(level, hid, text, attrs))
            i += 1
            continue
        m = re.match(r"^\{\{(demo|keys):([^}]*)\}\}$", st)
        if m:
            flush()
            out.append(ctx.directive(m.group(1), m.group(2).strip(), block=True))
            i += 1
            continue
        if st.startswith("|"):
            flush()
            rows = []
            while i < len(lines) and lines[i].strip().startswith("|"):
                rows.append([c.strip() for c in lines[i].strip().strip("|").split("|")])
                i += 1
            head, body = rows[0], [r for r in rows[1:] if not all(re.match(r"^:?-+:?$", c) for c in r)]
            t = ["<div class=\"tbl\"><table><thead><tr>"]
            t += [f"<th>{inline(c, ctx)}</th>" for c in head]
            t.append("</tr></thead><tbody>")
            for r in body:
                t.append("<tr>" + "".join(f"<td>{inline(c, ctx)}</td>" for c in r) + "</tr>")
            t.append("</tbody></table></div>")
            out.append("".join(t))
            continue
        if re.match(r"^(-|\d+\.)\s", st):
            flush()
            ordered = not st.startswith("-")
            items = []
            while i < len(lines) and lines[i].strip():
                s2 = lines[i].strip()
                mm = re.match(r"^(-|\d+\.)\s+(.*)$", s2)
                if mm:
                    items.append(mm.group(2))
                elif items:
                    items[-1] += " " + s2
                i += 1
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}>" + "".join(f"<li>{inline(x, ctx)}</li>" for x in items) + f"</{tag}>")
            continue
        if st.startswith(">"):
            flush()
            q = []
            while i < len(lines) and lines[i].strip().startswith(">"):
                q.append(lines[i].strip()[1:].strip())
                i += 1
            out.append(f"<aside class=\"tip\"><p>{inline(' '.join(q), ctx)}</p></aside>")
            continue
        para.append(st)
        i += 1
    flush()
    return "\n".join(out), heads


# ---------------------------------------------------------------- pages

class Page:
    """Context of one output page: language, depth (for relative links), directive rendering."""

    def __init__(self, site, lang, path):
        self.site, self.d, self.lang, self.path = site, site.d, lang, path
        depth = path.count("/")
        self.root = "../" * depth
        self.demos_used = False
        self.viewer = False

    def url(self, target):
        """Relative link: 'static/..', 'en/units/x.html' style targets are from the site root."""
        if re.match(r"^(https?:|mailto:|#|/)", target):
            return target
        if target.startswith("~/"):
            return self.root + target[2:]
        m = re.match(r"^((?:\.\./)*)commands\.html(?:#([\w-]+))?$", target)
        if m:
            # The commands are split into pages: send an anchor to the page that holds it.
            pages = self.site.command_pages(self.lang)
            return f"{m.group(1)}commands/" + (f"{pages.get(m.group(2), '')}#{m.group(2)}" if m.group(2) else "")
        return target

    def L(self, target):
        """Link to a page of this language from the site root, e.g. L('units/') ."""
        return f"{self.root}{self.lang}/{target}"

    def s(self, key, *a):
        return self.d.s(self.lang, key, *a)

    def unit_link(self, uid, icon=True):
        u = self.d.by_id.get(uid)
        if not u:
            return esc(uid)
        if u in self.d.civilian:
            return esc(self.d.name(self.lang, u))
        ic = self.site.icon_html(u, small=True) if icon else ""
        return f'<a class="ulink" href="{self.L("units/" + uid + ".html")}">{ic}{esc(self.d.name(self.lang, u))}</a>'

    def directive(self, kind, arg, block=False):
        if kind == "unit":
            return self.unit_link(arg)
        if kind == "key":
            return "+".join(f"<kbd>{esc(k)}</kbd>" for k in arg.split("+")) if arg != "+" else "<kbd>+</kbd>"
        if kind == "keys":
            parts = [p.strip() for p in arg.split("|")]
            row = [f'<span class="klab">{self.s("keys_default")}</span> {self.keys(parts[0])}']
            if len(parts) > 1 and parts[1]:
                row.append(f'<span class="klab">{self.s("keys_faf")}</span> {self.keys(parts[1])}')
            return f'<p class="keys">{"".join(f"<span>{r}</span>" for r in row)}</p>'
        if kind == "demo":
            return self.site.demo_html(self, arg)
        return esc(f"{{{{{kind}:{arg}}}}}")

    def keys(self, text):
        """'G, drag' -> <kbd>G</kbd>, drag ; 'Ctrl+K' -> keys joined by +."""
        out = []
        for i, tok in enumerate(re.split(r"(\s*,\s*|\s+/\s+|\s+or\s+|\s+або\s+|\s+)", text)):
            if i % 2 == 0 and re.fullmatch(r"[A-Z0-9`.,/]|F\d+|Esc|Tab|Shift|Ctrl|Alt|Space|LMB|RMB|MMB|Wheel|Ctrl\+[\w`]+|Shift\+[\w`]+|Alt\+[\w`]+|Ctrl\+Shift\+\w+|\d-\d|Ctrl\+\d-\d|Shift\+\d-\d", tok.strip()):
                out.append("+".join(f"<kbd>{esc(k)}</kbd>" for k in tok.strip().split("+")))
            else:
                out.append(esc(tok))
        return "".join(out)

    def heading(self, level, hid, text, attrs):
        icon = ""
        if attrs.get("order"):
            icon = f'<canvas class="ordericon" width="28" height="28" data-order="{esc(attrs["order"])}"></canvas>'
        badge = f'<span class="badge">{self.s("off_default")}</span>' if attrs.get("badge") == "off" else ""
        return f'<h{level} id="{hid}">{icon}{inline(text, self)}{badge}<a class="anchor" href="#{hid}" aria-label="link">#</a></h{level}>'


class Site:
    def __init__(self, out, offline):
        self.d = Data()
        self.out = out
        self.release = None if offline else fetch_release()
        self.clips = {p.stem: p.name for p in (SITE / "clips").glob("*") if p.suffix in (".webm", ".mp4")} if (SITE / "clips").exists() else {}
        self.media = set()

    # -- helpers

    def write(self, path, text):
        p = self.out / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")

    def copy_media(self, rel):
        """Copies assets/<rel> to media/<rel> once; returns the site path."""
        if rel not in self.media:
            src = ASSETS / rel
            if not src.exists():
                return None
            dst = self.out / "media" / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
            self.media.add(rel)
        return "media/" + rel

    def icon_html(self, u, small=False):
        ic = u["icon"]
        return (f'<canvas class="sicon{" sm" if small else ""}" width="{20 if small else 32}" height="{20 if small else 32}" '
                f'data-shape="{ic["shape"]}" data-glyphs="{",".join(ic.get("glyphs", []))}" '
                f'data-tier="{0 if ic.get("no_tier") else min(u.get("tier", 0), 3)}"></canvas>')

    def demo_html(self, page, did):
        page.demos_used = True
        clip = self.clips.get(did)
        title = page.s("demo_" + did.replace("-", "_"))
        tabs = ""
        video = ""
        if clip:
            tabs = (f'<div class="demotabs"><button class="on" data-show="diagram">{page.s("demo_diagram")}</button>'
                    f'<button data-show="clip">{page.s("demo_clip")}</button></div>')
            video = f'<video class="clip" src="{page.root}clips/{clip}" muted loop playsinline preload="none" hidden></video>'
        return (f'<figure class="demo" data-demo="{did}">'
                f'<div class="demohead"><span class="demotitle">{esc(title)}</span>{tabs}'
                f'<button class="replay" title="{page.s("demo_replay")}">{page.s("demo_replay")}</button></div>'
                f'<div class="demobox"><canvas class="democanvas" width="720" height="360"></canvas>{video}</div>'
                f'<figcaption class="democap"></figcaption></figure>')

    # -- layout

    NAV = [("home", ""), ("units", "units/"), ("commands", "commands/"), ("guides", "guides/"), ("mechanics", "mechanics.html"), ("changelog", "changelog.html")]

    def layout(self, page, title, body, section, extra_head="", desc=""):
        p = page
        nav = []
        for key, target in self.NAV:
            on = ' class="on"' if key == section else ""
            nav.append(f'<a href="{p.L(target)}"{on}>{p.s("nav_" + key)}</a>')
        other = [l for l in LANGS if l != p.lang]
        sub = p.path.split("/", 1)[1] if "/" in p.path else "index.html"
        langs = "".join(
            f'<a href="{p.root}{l}/{sub}" hreflang="{l}" data-setlang="{l}">{self.d.s(l, "lang_short")}</a>' for l in other
        )
        scripts = [f'<script type="module" src="{p.root}static/js/site.js"></script>']
        if p.demos_used:
            scripts.insert(0, f'<script type="application/json" id="demo-data">{self.demo_data(p.lang)}</script>')
            scripts.append(f'<script type="module" src="{p.root}static/js/demos.js"></script>')
        if p.viewer:
            extra_head += (f'<script type="importmap">{{"imports":{{"three":"{p.root}static/vendor/three/three.module.min.js"}}}}</script>')
            scripts.append(f'<script type="module" src="{p.root}static/js/viewer.js"></script>')
        full = f"{title} | Long Range" if section != "home" else f"Long Range | {p.s('tagline')}"
        return f"""<!doctype html>
<html lang="{p.lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(full)}</title>
<meta name="description" content="{esc(desc or p.s('meta_desc'))}">
<link rel="icon" href="{p.root}static/img/icon.png">
<link rel="stylesheet" href="{p.root}static/css/site.css">
{extra_head}
</head>
<body data-root="{p.root}" data-lang="{p.lang}">
<header class="top">
  <a class="brand" href="{p.L('')}">LONG RANGE</a>
  <nav class="main">{''.join(nav)}</nav>
  <div class="topright">{langs}<a href="https://github.com/{REPO}" class="gh">GitHub</a></div>
</header>
<main>
{body}
</main>
<footer class="foot">
  <span>Long Range {esc(self.version_text())}</span>
  <span>{p.s('footer_license')}</span>
  <a href="https://github.com/{REPO}/issues">{p.s('footer_issues')}</a>
</footer>
{''.join(scripts)}
</body>
</html>
"""

    def demo_data(self, lang):
        """What the demos need in the page's language: the game's own order hints, unit names, captions."""
        d, r = self.d, self.d.rules
        hints = {k: v for k, v in d.lang[lang].get("hud_orders", {}).items() if k.startswith("hint")}
        v = {"front": fmt(r["armor_front"] * 100), "side": fmt(r["armor_side"] * 100), "rear": fmt(r["armor_rear"] * 100)}
        caps = {k: [c.format(**v) for c in lst] for k, lst in d.strings[lang]["caps"].items()}
        data = {"hints": hints, "names": {u["id"]: d.name(lang, u) for u in d.units}, "caps": caps,
                "words": d.strings[lang]["words"], "vars": v}
        return json.dumps(data, ensure_ascii=False).replace("</", "<\\/")

    def version_text(self):
        return self.release["tag"] if self.release else ""

    # -- build

    def build(self):
        if self.out.exists():
            shutil.rmtree(self.out)
        shutil.copytree(SITE / "static", self.out / "static")
        if (SITE / "clips").exists():
            shutil.copytree(SITE / "clips", self.out / "clips")
        (self.out / ".nojekyll").write_text("")
        self.write("index.html", self.root_index())
        for lang in LANGS:
            self.home(lang)
            for fac in self.d.factions:
                self.unit_index(lang, fac)
            for u in self.d.units:
                self.unit_page(lang, u)
            self.civilian_page(lang)
            self.commands(lang)
            self.guides(lang)
            self.mechanics(lang)
            self.changelog(lang)
        for lang in LANGS:
            p = Page(self, lang, f"{lang}/commands.html")
            m = json.dumps(self.command_pages(lang))
            self.write(p.path, f"<!doctype html><meta charset=utf-8><title>Long Range</title><script>(function(){{var m={m},h=location.hash.slice(1);location.replace('commands/'+(m[h]?m[h]+'#'+h:''));}})();</script><a href=\"commands/\">commands</a>")
        self.write("404.html", self.root_index(not_found=True))
        print(f"built {self.out} ({len(self.media)} media files, release {self.version_text() or 'unknown'})")

    def root_index(self, not_found=False):
        base = "/" + REPO.split("/")[1] + "/" if not_found else ""
        return f"""<!doctype html>
<html><head><meta charset="utf-8"><title>Long Range</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="{base}static/css/site.css">
<script>
(function(){{var l=null;try{{l=localStorage.getItem('lr-lang')}}catch(e){{}}
if(!l){{var n=(navigator.languages||[navigator.language||'en']).join(',').toLowerCase();l=/(^|,)uk/.test(n)?'uk':'en';}}
location.replace('{base}'+l+'/'{'' if not not_found else ''});}})();
</script>
<meta http-equiv="refresh" content="1;url={base}en/">
</head><body class="redirect"><p><a href="{base}en/">Long Range</a></p></body></html>
"""

    # -- home

    def home(self, lang):
        p = Page(self, lang, f"{lang}/index.html")
        r = self.release
        assets = json.dumps(r or {}, ensure_ascii=False)
        intro, _ = markdown(front_matter(read(SITE / f"content/{lang}/home.md"))[1], p)
        hero = self.copy_hero()
        latest = f"https://github.com/{REPO}/releases/latest"
        ver = esc(r["tag"]) if r else ""
        date = esc(r["date"]) if r else ""

        def dl(os_id, label, archive_hint):
            a = (r or {}).get(os_id) or {}
            href = a.get("url") or latest
            size = f'{a["size"] / 1e6:.0f} MB' if a.get("size") else ""
            name = esc(a.get("name") or archive_hint)
            return (f'<div class="dl" data-os="{os_id}">'
                    f'<a class="btn primary" href="{esc(href)}" data-dl="{os_id}">{p.s("download_for", label)}</a>'
                    f'<div class="dlmeta"><span class="fname">{name}</span><span class="fsize">{size}</span></div></div>')

        steps = {}
        for os_id in ("windows", "linux"):
            items = "".join(f"<li>{inline(x, p)}</li>" for x in self.d.strings[lang][f"steps_{os_id}"])
            steps[os_id] = f'<ol class="steps" data-os="{os_id}">{items}</ol>'
        notes = "".join(f"<li>{inline(x, p)}</li>" for x in self.d.strings[lang]["install_notes"])
        cards = []
        for key, target in [("units", "units/"), ("commands", "commands/"), ("guides", "guides/"), ("mechanics", "mechanics.html")]:
            cards.append(f'<a class="card" href="{p.L(target)}"><span class="ct">{p.s("nav_" + key)}</span><span class="cd">{p.s("card_" + key)}</span></a>')
        body = f"""
<section class="hero" style="background-image:url('{p.root}{hero}')">
  <div class="heroin">
    <h1 class="title">LONG RANGE</h1>
    <p class="tagline">{p.s('tagline')}</p>
  </div>
</section>
<section class="wrap getit" id="download" data-release='{esc(assets)}' data-latest="{latest}">
  <div class="getl">
    <h2 class="plate-h">{p.s('download')}</h2>
    <div class="osswitch" role="tablist">
      <span class="klab">{p.s('system')}</span>
      <button data-os="windows" role="tab">Windows</button><button data-os="linux" role="tab">Linux</button>
    </div>
    {dl('windows', 'Windows', 'longrange-…-windows-x86_64.zip')}
    {dl('linux', 'Linux', 'longrange-…-linux-x86_64.tar.gz')}
    <p class="ver"><span class="klab">{p.s('version')}</span> <span class="vtag">{ver}</span> <span class="vdate">{date}</span>
       <a href="{latest}">{p.s('all_files')}</a> · <a href="{p.L('changelog.html')}">{p.s('nav_changelog')}</a></p>
    <p class="other-os" hidden>{p.s('other_os')}</p>
    <h3>{p.s('requirements')}</h3>
    <ul class="notes req">{''.join(f"<li>{inline(x, p)}</li>" for x in self.d.strings[lang]['req_list'])}</ul>
  </div>
  <div class="getr">
    <h3>{p.s('install')}</h3>
    {steps['windows']}{steps['linux']}
    <ul class="notes">{notes}</ul>
  </div>
</section>
<section class="wrap intro">{intro}</section>
<section class="wrap cards">{''.join(cards)}</section>
"""
        self.write(p.path, self.layout(p, "Long Range", body, "home"))

    def copy_hero(self):
        src = SITE / "static/img/hero.jpg"
        return "static/img/hero.jpg" if src.exists() else (self.copy_media("ui/menu_bg.png") or "")

    # -- units

    def unit_row(self, p, u):
        d = self.d
        uid = u["id"]
        portrait = self.copy_media(u["portrait"]) if u.get("portrait") else None
        img = f'<img src="{p.root}{portrait}" alt="" width="40" height="40" loading="lazy">' if portrait else '<span class="noimg"></span>'
        cost = u["cost"]
        dps = unit_dps(u)
        rng = unit_range(u)
        speed = (u.get("move") or {}).get("speed", 0)
        role = ", ".join(p.s("role_" + r) for r in roles(u))
        dom = domain(u)
        sp = " spawned" if uid in d.spawned_by else ""
        return (f'<tr data-domain="{dom}" data-tier="{u.get("tier", 0)}" class="{sp.strip()}">'
                f'<td class="ic">{img}</td>'
                f'<td class="nm"><a href="{p.L("units/" + uid + ".html")}">{self.icon_html(u, small=True)}{esc(d.name(p.lang, u))}</a><span class="role">{esc(role)}</span></td>'
                f'<td data-v="{u.get("tier", 0)}">T{u.get("tier", 0)}</td>'
                f'<td data-v="{DOMAINS.index(dom)}">{p.s("domain_" + dom)}</td>'
                f'<td data-v="{u["hp"]}">{fmt(u["hp"])}</td>'
                f'<td data-v="{cost["mass"]}" class="m">{fmt(cost["mass"])}</td>'
                f'<td data-v="{cost["energy"]}" class="e">{fmt(cost["energy"])}</td>'
                f'<td data-v="{dps:.3f}">{fmt(round(dps, 1)) if dps else "–"}</td>'
                f'<td data-v="{rng}">{fmt(rng) if rng else "–"}</td>'
                f'<td data-v="{speed}">{fmt(float(speed)) if speed else "–"}</td>'
                f'<td data-v="{u.get("vision", 0)}">{fmt(u.get("vision", 0)) or "–"}</td></tr>')

    def faction_page(self, fac):
        return "units/" if fac["id"] == self.d.factions[0]["id"] else f"units/faction-{fac['id']}.html"

    def faction_nav(self, p, current):
        """Sub-navigation of the unit pages: one tab per playable faction, then the map buildings."""
        tabs = [(self.faction_page(f), p.s("faction_" + f["id"]), f["id"] == current) for f in self.d.factions]
        tabs.append(("units/civilian.html", p.s("map_buildings"), current == "civilian"))
        return '<div class="subnav">' + "".join(
            f'<a{" class=on" if on else ""} href="{p.L(href)}">{esc(label)}</a>' for href, label, on in tabs) + "</div>"

    def unit_index(self, lang, fac):
        path = "units/index.html" if fac is self.d.factions[0] else f"units/faction-{fac['id']}.html"
        p = Page(self, lang, f"{lang}/{path}")
        d = self.d
        units = [u for u in d.units if u["_fac"] == fac["id"]]
        heads = [("", ""), ("col_name", "s"), ("col_tier", "n"), ("col_class", "n"), ("col_hp", "n"), ("col_mass", "n"),
                 ("col_energy", "n"), ("col_dps", "n"), ("col_range", "n"), ("col_speed", "n"), ("col_vision", "n")]
        th = "".join(f'<th{" data-sort=" + chr(34) + k + chr(34) if k else ""}>{p.s(h) if h else ""}</th>' for h, k in heads)
        order = sorted(units, key=list_order)
        rows = "".join(self.unit_row(p, u) for u in order)
        dom_btns = f'<button class="on" data-domain="all">{p.s("all")}</button>' + "".join(
            f'<button data-domain="{x}">{p.s("domain_" + x)}</button>' for x in DOMAINS if any(domain(u) == x for u in units))
        tiers = sorted({u.get("tier", 0) for u in units})
        tier_btns = f'<button class="on" data-tier="all">{p.s("all")}</button>' + "".join(
            f'<button data-tier="{t}">T{t}</button>' for t in tiers)
        body = f"""
<div class="wrap">
  <div class="pagehead"><h1>{p.s('nav_units')}</h1><p class="lead">{p.s('units_lead_' + fac['id'], len(units))}</p></div>
  {self.faction_nav(p, fac['id'])}
  <div class="filters">
    <div class="fgroup">{dom_btns}</div>
    <div class="fgroup">{tier_btns}</div>
    <input type="search" class="ufind" placeholder="{p.s('search')}" aria-label="{p.s('search')}">
  </div>
  <div class="tbl"><table class="units sortable"><thead><tr>{th}</tr></thead><tbody>{rows}</tbody></table></div>
  <p class="note">{p.s('units_note')}</p>
</div>"""
        self.write(p.path, self.layout(p, p.s("nav_units"), body, "units"))

    def builders_of(self, u):
        cat = u.get("built_by")
        if not cat:
            return []
        out = []
        for b in self.d.units:
            if b["_fac"] != u["_fac"]:
                continue
            bd = b.get("build")
            if bd and cat in bd.get("categories", []) and u.get("tier", 0) <= bd.get("tier", 0):
                out.append(b)
        return out

    def builds(self, u):
        bd = u.get("build")
        if not bd or not bd.get("categories"):
            return []
        return [o for o in self.d.units if o["_fac"] == u["_fac"] and o.get("built_by") in bd["categories"] and o.get("tier", 0) <= bd.get("tier", 0)]

    def unit_page(self, lang, u):
        p = Page(self, lang, f"{lang}/units/{u['id']}.html")
        p.viewer = True
        d, r = self.d, self.d.rules
        name = d.name(lang, u)
        s = p.s

        def row(label, value, cls=""):
            return f'<tr class="{cls}"><th>{label}</th><td>{value}</td></tr>' if value not in (None, "", "0") else ""

        def block(title, rows_html, cls=""):
            return f'<section class="statblock {cls}"><h3>{title}</h3><table>{rows_html}</table></section>' if rows_html else ""

        # Model
        m = u.get("model", {})
        model_attrs = ""
        if m.get("mesh"):
            files = {k: self.copy_media(m[k]) for k in ("mesh", "albedo", "team_mask", "normal") if m.get(k)}
            model_attrs = " ".join(f'data-{k.replace("_", "-")}="{p.root}{v}"' for k, v in files.items() if v)
            model_attrs += f' data-brightness="{m.get("brightness", 2.1)}"'
        colors = r["player_colors"][:8]
        swatches = "".join(
            f'<button class="sw{" on" if i == 0 else ""}" style="background:rgb({",".join(str(int(c * 255)) for c in col)})" data-color="{",".join(str(c) for c in col)}" aria-label="team {i + 1}"></button>'
            for i, col in enumerate(colors))
        viewer = (f'<div class="viewer" {model_attrs} data-size="{",".join(str(x) for x in u.get("size", [1, 1, 1]))}">'
                  f'<canvas class="vcanvas"></canvas><div class="vhint">{s("viewer_hint")}</div>'
                  f'<div class="vbar"><span class="klab">{s("team_colour")}</span>{swatches}'
                  f'<button class="vspin on">{s("viewer_spin")}</button></div></div>') if model_attrs else f'<div class="viewer none"><p>{s("no_model")}</p></div>'

        # General
        mv = u.get("move") or {}
        gen = row(s("st_hp"), fmt(u["hp"]))
        gen += row(s("st_armor"), f'<a href="{p.L("mechanics.html")}#armor">{esc(u["armor"])}</a>')
        if u.get("regen"):
            gen += row(s("st_regen"), s("per_sec", fmt(u["regen"], 2)))
        if u.get("reactive"):
            gen += row(s("st_reactive"), s("reactive_val", u["reactive"]["charges"], fmt(u["reactive"]["block"] * 100)))
        gen += row(s("st_vision"), fmt(u.get("vision", 0)))
        if u.get("binoculars"):
            b = u["binoculars"]
            gen += row(s("st_binoculars"), s("binoculars_val", fmt(b["range"]), fmt(b["angle"])))
        if u.get("spot_time"):
            gen += row(s("st_spot"), s("spot_val", fmt(u["spot_time"]), fmt(u.get("spot_time_moving", u["spot_time"]))))
        st = 3 if u.get("radar_stealth") else u.get("stealth", 0)
        if st:
            gen += row(s("st_stealth"), s(f"stealth_{st}"))
        for k, lvl in (("radar", 1), ("radar2", 2), ("radar3", 3)):
            if u.get(k):
                gen += row(s("st_radar", lvl), fmt(u[k]))
        if u.get("jammer"):
            gen += row(s("st_jammer"), s("jammer_val", fmt(u["jammer"]["radius"]), fmt(u["jammer"]["time"])))
        if u.get("decoys"):
            dc = u["decoys"]
            gen += row(s("st_decoys"), s("decoys_val", dc["count"], fmt(dc["radius"]), fmt(dc["cooldown"])))
        if u.get("satellite"):
            gen += row(s("st_satellite"), s("satellite_val", fmt(u["satellite"]["vision"])))
        if u.get("drone"):
            dr = u["drone"]
            gen += row(s("st_drone"), s("drone_val", p.unit_link(dr["unit"]), fmt(dr["cooldown"]), fmt(dr["leash"])))
        if u.get("assault"):
            gen += row(s("st_assault"), s("per_sec", fmt(u["assault"])))
        if u.get("fieldwork"):
            gen += row(s("st_cover"), f'{fmt(u["fieldwork"]["cover"] * 100)}%')
        if u.get("death"):
            gen += row(s("st_death"), s("death_val", fmt(u["death"]["damage"]), fmt(u["death"]["radius"])))
        if u.get("footprint"):
            gen += row(s("st_footprint"), s("footprint_val", u["footprint"], u["footprint"]))
        if u.get("needs_deposit"):
            gen += row(s("st_placement"), s("needs_deposit"))
        if u.get("shore"):
            gen += row(s("st_placement"), s("shore"))

        mov = ""
        if mv.get("kind") and mv["kind"] != "none":
            kind = "naval" if mv.get("naval") else ("amphibious" if mv.get("amphibious") else mv["kind"])
            mov += row(s("st_move"), s("move_" + kind))
            mov += row(s("st_speed"), fmt(float(mv.get("speed", 0))))
            if mv.get("reverse"):
                mov += row(s("st_reverse"), fmt(float(mv["reverse"])))
            if mv.get("accel"):
                mov += row(s("st_accel"), fmt(float(mv["accel"])))
            mov += row(s("st_turn"), s("deg_s", fmt(mv.get("turn", 0))))
            if mv.get("altitude"):
                mov += row(s("st_altitude"), fmt(mv["altitude"]))
            if u.get("cargo") is not None or domain(u) in ("land", "infantry"):
                mov += row(s("st_cargo"), str(u.get("cargo", 1)) if u.get("cargo", 1) else s("cannot_ride"))

        cost = u["cost"]
        cst = row(s("st_mass"), f'<span class="m">{fmt(cost["mass"])}</span>')
        cst += row(s("st_energy"), f'<span class="e">{fmt(cost["energy"])}</span>')
        cst += row(s("st_work"), fmt(cost["time"]))
        builders = self.builders_of(u)
        if builders:
            b = min(builders, key=lambda x: (x["build"].get("tier", 0), -x["build"]["rate"]))
            secs = cost["time"] / b["build"]["rate"]
            cst += row(s("st_time"), s("time_val", fmt(round(secs, 1)), f'<a href="{p.L("units/" + b["id"] + ".html")}">{esc(d.name(lang, b))}</a>', fmt(b["build"]["rate"])))

        eco = u.get("eco") or {}
        ec = ""
        if eco.get("mass"):
            ec += row(s("st_make_mass"), s("per_sec", f'<span class="m">+{fmt(eco["mass"])}</span>'))
        if eco.get("energy"):
            ec += row(s("st_make_energy"), s("per_sec", f'<span class="e">+{fmt(eco["energy"])}</span>'))
        if eco.get("upkeep"):
            ec += row(s("st_upkeep"), s("per_sec", f'<span class="e">−{fmt(eco["upkeep"])}</span>'))
        if eco.get("store_mass"):
            ec += row(s("st_store_mass"), fmt(eco["store_mass"]))
        if eco.get("store_energy"):
            ec += row(s("st_store_energy"), fmt(eco["store_energy"]))

        bl = ""
        bd = u.get("build")
        if bd and (bd.get("categories") or bd.get("station")):
            bl += row(s("st_build_rate"), fmt(bd["rate"]))
            if bd.get("range"):
                bl += row(s("st_build_range"), fmt(bd["range"]))
            if bd.get("station"):
                bl += row(s("st_station"), s("station_val"))
            if bd.get("categories"):
                bl += row(s("st_build_tier"), f'T{bd.get("tier", 1)}')
        tr = ""
        if u.get("transport"):
            t = u["transport"]
            tr += row(s("st_capacity"), str(t["capacity"]))
            if domain(u) in ("structure", "fortification"):
                tr += row(s("st_garrison"), s("garrison_val"))
            if t.get("vision"):
                tr += row(s("st_roof_vision"), f'×{fmt(t["vision"])}')

        # Weapons
        wh = ""
        for w in u.get("weapons", []):
            wr = row(s("w_kind"), s("wk_" + w["kind"]))
            dt = w.get("damage_type", "Normal")
            dmg = fmt(w["damage"]) + (f' × {w["salvo"]}' if w.get("salvo", 1) > 1 else "")
            wr += row(s("w_damage"), f'{dmg} <span class="dim">{esc(dt)}</span>')
            if w.get("suicide"):
                wr += row(s("w_suicide"), s("suicide_val"))
            else:
                wr += row(s("w_reload"), s("secs", fmt(w["reload"], 2)))
                wr += row(s("w_dps"), fmt(round(weapon_dps(w), 1)))
            wr += row(s("w_range"), fmt(w["range"]) + (f' <span class="dim">({s("min_range", fmt(w["min_range"]))})</span>' if w.get("min_range") else ""))
            if w.get("radius"):
                wr += row(s("w_radius"), fmt(w["radius"], 2))
            tg = w.get("targets", ["land"])
            wr += row(s("w_targets"), ", ".join(s("tg_" + x) for x in tg))
            wr += row(s("w_speed"), fmt(w["speed"]))
            if w.get("spread"):
                wr += row(s("w_spread"), fmt(w["spread"], 2))
            if w.get("aim_time"):
                wr += row(s("w_aim"), s("secs", fmt(w["aim_time"], 2)))
            if w.get("hold"):
                wr += row(s("w_hold"), s("hold_val", fmt(w["hold"])))
            if w.get("ammo") and not w.get("suicide"):
                am = str(w["ammo"])
                if w.get("rearm"):
                    am += " " + s("rearm_val", fmt(w["rearm"]), fmt(w.get("rearm_mass", 0)))
                wr += row(s("w_ammo"), am)
            if w.get("turret"):
                wr += row(s("w_traverse"), s("deg_s", fmt(w["turret"].get("yaw_speed", 0))))
            elif not w.get("suicide") and w["kind"] in ("direct", "arc", "high_arc"):
                wr += row(s("w_traverse"), s("fixed_gun"))
            if w.get("turn_rate"):
                wr += row(s("w_turn_rate"), s("deg_s", fmt(w["turn_rate"])))
            if w.get("prefer"):
                wr += row(s("w_prefer"), s("pref_" + w["prefer"]))
            if w.get("snipe"):
                wr += row(s("w_snipe"), s("snipe_val"))
            wh += f'<section class="statblock weapon"><h3>{esc(d.weapon_name(lang, w))}</h3><table>{wr}</table></section>'

        # Damage taken
        arm = r["armor"].get(u["armor"], {})
        taken = "".join(
            f'<td class="{mul_cls(arm.get(dt, 1))}">{fmt(arm.get(dt, 1) * 100)}%</td>' for dt in r["damage_types"])
        taken_tbl = (f'<section class="statblock taken"><h3>{s("damage_taken")}</h3><table class="grid"><thead><tr>'
                     + "".join(f"<th>{esc(dt)}</th>" for dt in r["damage_types"])
                     + f"</tr></thead><tbody><tr>{taken}</tr></tbody></table>"
                     + (f'<p class="note">{s("armor_angle_note", fmt(r["armor_front"] * 100), fmt(r["armor_side"] * 100), fmt(r["armor_rear"] * 100))}</p>' if "armored" in u.get("categories", []) else "")
                     + "</section>")

        # Relations
        rel = []
        if builders:
            rel.append(f'<div class="rel"><h3>{s("built_by")}</h3><div class="ulist">{"".join(p.unit_link(b["id"]) for b in builders)}</div></div>')
        if u["id"] in d.spawned_by:
            rel.append(f'<div class="rel"><h3>{s("spawned_by")}</h3><div class="ulist">{p.unit_link(d.spawned_by[u["id"]])}</div></div>')
        if u["id"] in d.upgraded_from:
            rel.append(f'<div class="rel"><h3>{s("upgrade_from")}</h3><div class="ulist">{p.unit_link(d.upgraded_from[u["id"]])}</div></div>')
        if u.get("upgrade"):
            rel.append(f'<div class="rel"><h3>{s("upgrade_to")}</h3><div class="ulist">{p.unit_link(u["upgrade"])} <span class="dim">{s("upgrade_key")}</span></div></div>')
        bl_units = self.builds(u)
        if bl_units:
            rel.append(f'<div class="rel wide"><h3>{s("builds")}</h3><div class="ulist">{"".join(p.unit_link(x["id"]) for x in sorted(bl_units, key=lambda x: (x.get("tier", 0), DOMAINS.index(domain(x)))))}</div></div>')

        # Prev / next in list order
        order = sorted((x for x in d.units if x["_fac"] == u["_fac"]), key=list_order)
        i = order.index(u)
        prev_u, next_u = order[i - 1], order[(i + 1) % len(order)]
        portrait = self.copy_media(u["portrait"]) if u.get("portrait") else None
        role = " · ".join(p.s("role_" + x) for x in roles(u))
        body = f"""
<div class="wrap unitpage">
  <div class="crumbs"><a href="{p.L(self.faction_page(next(f for f in d.factions if f['id'] == u['_fac'])))}">{s('nav_units')} · {s('faction_' + u['_fac'])}</a> / <span>{s('domain_' + domain(u))}</span></div>
  <div class="unithead">
    {f'<img class="portrait" src="{p.root}{portrait}" alt="" width="64" height="64">' if portrait else ''}
    <div>
      <h1>{esc(name)}</h1>
      <p class="sub">{self.icon_html(u)}<span>T{u.get('tier', 0)}</span><span>{s('domain_' + domain(u))}</span><span>{esc(role)}</span><code>{u['id']}</code></p>
    </div>
  </div>
  <p class="udesc">{esc(d.desc(lang, u))}</p>
  <div class="ugrid">
    <div class="uleft">{viewer}{''.join(rel)}</div>
    <div class="uright">
      <div class="blocks">
        {block(s('sec_general'), gen)}
        {block(s('sec_cost'), cst)}
        {block(s('sec_move'), mov)}
        {block(s('sec_eco'), ec)}
        {block(s('sec_build'), bl)}
        {block(s('sec_transport'), tr)}
      </div>
      {'<h2 class="sech">' + s('sec_weapons') + '</h2><div class="blocks">' + wh + '</div>' if wh else ''}
      {taken_tbl}
    </div>
  </div>
  <nav class="prevnext"><a href="{prev_u['id']}.html">{esc(d.name(lang, prev_u))}</a><a href="{next_u['id']}.html">{esc(d.name(lang, next_u))}</a></nav>
</div>"""
        self.write(p.path, self.layout(p, name, body, "units", desc=d.desc(lang, u)))

    def civilian_page(self, lang):
        p = Page(self, lang, f"{lang}/units/civilian.html")
        d, s = self.d, p.s
        share = d.rules.get("wreck_mass_fraction", 0.6)
        rows = []
        for u in sorted(d.civilian, key=lambda x: (x["hp"], x["name"])):
            t = u.get("transport")
            notes = s("civ_armed") if u.get("weapons") else ""
            fp = u.get("footprint")
            rec = u["cost"]["mass"] * share
            rows.append(f'<tr><td>{esc(d.name(lang, u))}</td><td data-v="{u["hp"]}">{fmt(u["hp"])}</td>'
                        f'<td data-v="{fp or 0}">{f"{fp}×{fp}" if fp else ""}</td>'
                        f'<td data-v="{rec}" class="m">{fmt(round(rec, 1))}</td>'
                        f'<td data-v="{t["capacity"] if t else 0}">{t["capacity"] if t else "–"}</td><td>{notes}</td></tr>')
        heads = [("col_name", "s"), ("col_hp", "n"), ("col_footprint", "n"), ("col_reclaim", "n"), ("col_garrison", "n"), ("col_notes", "")]
        th = "".join(f'<th{" data-sort=" + chr(34) + k + chr(34) if k else ""}>{s(h)}</th>' for h, k in heads)
        armor = d.rules["armor"].get("Civilian", {})
        body = f"""
<div class="wrap">
  <div class="pagehead"><h1>{s('map_buildings')}</h1><p class="lead">{s('civ_lead', len(d.civilian))}</p></div>
  {self.faction_nav(p, 'civilian')}
  <div class="cols2">{''.join(f"<p>{inline(x, p)}</p>" for x in d.strings[lang]['civ_text'])}</div>
  <p class="note">{s('civ_armor')} {' · '.join(f"{esc(k)} {fmt(v * 100)}%" for k, v in armor.items())}</p>
  <div class="tbl"><table class="sortable civ"><thead><tr>{th}</tr></thead><tbody>{''.join(rows)}</tbody></table></div>
</div>"""
        self.write(p.path, self.layout(p, s("map_buildings"), body, "units"))

    # -- hand-written pages

    def doc_files(self, lang, kind):
        files = sorted(f for f in (SITE / f"content/{lang}/{kind}").glob("*.md") if not f.name.startswith("_"))
        if lang != "en":
            # A page not translated yet is shown in English.
            have = {f.name for f in files}
            files = sorted(files + [f for f in (SITE / f"content/en/{kind}").glob("[0-9]*.md") if f.name not in have], key=lambda f: f.name)
        return files

    def commands(self, lang):
        self.doc_set(lang, "commands")

    def guides(self, lang):
        self.doc_set(lang, "guides")

    def doc_set(self, lang, kind):
        """Numbered Markdown pages under site/content/<lang>/<kind>/ with an index page: guides, commands."""
        metas = []
        for f in self.doc_files(lang, kind):
            meta, src = front_matter(read(f))
            metas.append((f, meta, src))
        idx = Page(self, lang, f"{lang}/{kind}/index.html")
        imeta, _ = front_matter(read(SITE / f"content/{lang}/{kind}/_index.md"))
        title = imeta.get("title") or idx.s("nav_" + kind)
        lead = inline(imeta.get("summary") or idx.s(kind + "_lead"), idx)
        items = []
        for f, m, src in metas:
            sub = ""
            if kind == "commands":
                # Every order on that page, linked, with its order glyph.
                links = []
                for mm in re.finditer(r"(?m)^## (.*?)\s*\{#([\w-]+)([^}]*)\}", src):
                    attrs = dict(re.findall(r"(\w+)=([\w-]+)", mm.group(3)))
                    ic = f'<canvas class="ordericon sm" width="18" height="18" data-order="{attrs["order"]}"></canvas>' if attrs.get("order") else '<span class="oi"></span>'
                    off = f' <span class="badge">{idx.s("off_default")}</span>' if attrs.get("badge") == "off" else ""
                    links.append(f'<a href="{f.stem[3:]}.html#{mm.group(2)}">{ic}{inline(mm.group(1), idx)}{off}</a>')
                sub = f'<span class="gcmds">{"".join(links)}</span>'
            items.append(f'<div class="gitem"><a class="gcover" href="{f.stem[3:]}.html" aria-label="{esc(m.get("title", ""))}"></a><span class="gn">{f.stem[:2]}</span>'
                         f'<a class="gt" href="{f.stem[3:]}.html">{esc(m.get("title", f.stem))}</a><span class="gs">{inline(m.get("summary", ""), idx)}</span>{sub}</div>')
        body = f"""
<div class="wrap">
  <div class="pagehead"><h1>{esc(title)}</h1><p class="lead">{lead}</p></div>
  <div class="glist{' cmds' if kind == 'commands' else ''}">{''.join(items)}</div>
</div>"""
        if kind == "commands":
            body += self.anchor_redirect(idx)
        self.write(idx.path, self.layout(idx, title, body, kind))
        for k, (f, meta, src) in enumerate(metas):
            p = Page(self, lang, f"{lang}/{kind}/{f.stem[3:]}.html")
            src = re.sub(r"\]\((\d\d)-([\w-]+)\.html", r"](\2.html", src)
            html_, heads = markdown(src, p)
            toc = "".join(f'<a href="#{hid}" class="l{lvl}">{inline(t, p)}</a>' for lvl, hid, t, _ in heads if lvl == 2)
            side = "".join(
                f'<a href="{g.stem[3:]}.html"{" class=" + chr(34) + "on" + chr(34) if g == f else ""}>{esc(m.get("title", g.stem))}</a>'
                for g, m, _ in metas)
            untranslated = f'<p class="note">{p.s("not_translated")}</p>' if lang != "en" and "/en/" in str(f) else ""
            prev_l = f'<a href="{metas[k - 1][0].stem[3:]}.html">{esc(metas[k - 1][1].get("title", ""))}</a>' if k > 0 else "<span></span>"
            next_l = f'<a href="{metas[k + 1][0].stem[3:]}.html">{esc(metas[k + 1][1].get("title", ""))}</a>' if k + 1 < len(metas) else "<span></span>"
            body = f"""
<div class="wrap withside">
  <aside class="side"><div class="sidein"><h4>{esc(title)}</h4>{side}{('<h4>' + p.s('on_this_page') + '</h4>' + toc) if toc else ''}</div></aside>
  <article class="doc {kind}">
    <div class="crumbs"><a href="./">{esc(title)}</a> / <span>{f.stem[:2]}</span></div>
    <div class="pagehead"><h1>{esc(meta.get('title', ''))}</h1><p class="lead">{inline(meta.get('summary', ''), p)}</p></div>
    {untranslated}
    {html_}
    <nav class="prevnext">{prev_l}{next_l}</nav>
  </article>
</div>"""
            self.write(p.path, self.layout(p, meta.get("title", ""), body, kind, desc=meta.get("summary", "")))

    def command_pages(self, lang):
        if not hasattr(self, "_cmd_pages"):
            self._cmd_pages = {}
        if lang not in self._cmd_pages:
            self._cmd_pages[lang] = self._command_pages(lang)
        return self._cmd_pages[lang]

    def _command_pages(self, lang):
        """Order anchor -> page of the commands section it is on ('ground-fire' -> 'combat.html')."""
        out = {}
        for f in self.doc_files(lang, "commands"):
            for hid in re.findall(r"(?m)^## .*?\{#([\w-]+)", read(f)):
                out[hid] = f.stem[3:] + ".html"
        return out

    def anchor_redirect(self, p):
        """Old links (commands.html#ground-fire, commands/#ground-fire) land on the right page."""
        m = json.dumps(self.command_pages(p.lang))
        return f"<script>(function(){{var m={m},h=location.hash.slice(1);if(m[h])location.replace(m[h]+'#'+h);}})();</script>"

    def mechanics(self, lang):
        p = Page(self, lang, f"{lang}/mechanics.html")
        d, r, s = self.d, self.d.rules, p.s
        dts = r["damage_types"]
        users = {}
        for u in d.units:
            users.setdefault(u["armor"], []).append(u)
        arows = []
        for cls, mult in r["armor"].items():
            cells = "".join(f'<td class="{mul_cls(mult.get(dt, 1))}">{fmt(mult.get(dt, 1) * 100)}%</td>' for dt in dts)
            who = "".join(p.unit_link(u["id"]) for u in users.get(cls, []))
            cnt = (f'<details><summary>{len(users[cls])}</summary><div class="ulist">{who}</div></details>' if who
                   else f'<a href="{p.L("units/civilian.html")}">{s("map_buildings")}</a>')
            arows.append(f'<tr><th>{esc(cls)}</th>{cells}<td class="who">{cnt}</td></tr>')
        wpn = {}
        for u in d.units:
            for w in u.get("weapons", []):
                wpn.setdefault(w.get("damage_type", "Normal"), []).append(f"{d.name(lang, u)}: {d.weapon_name(lang, w)}")
        dtrows = "".join(f'<tr><th>{esc(dt)}</th><td>{s("dt_" + dt)}<div class="dim small">{esc(" · ".join(wpn.get(dt, [])))}</div></td></tr>' for dt in dts)
        # Labels and explanations come from the game's own preset form texts (assets/lang, preset_rules).
        pr = d.lang[lang].get("preset_rules", {})
        pr_en = d.lang["en"]["preset_rules"]

        def ptxt(k):
            return pr.get(k) or pr_en.get(k, "")
        swrows = ""
        for k in pr_en:
            if k.startswith("switch_") and not k.endswith("_tip"):
                key = k[len("switch_"):]
                v = r.get(key)
                if isinstance(v, dict):
                    v = v.get("enabled")
                if v is None:
                    continue
                swrows += (f'<tr><th>{esc(ptxt(k))}<br><code>{key}</code></th><td class="{"on" if v else "off"}">{s("on") if v else s("off")}</td>'
                           f'<td>{esc(ptxt(k + "_tip"))}</td></tr>')
        groups = [("eco", s("grp_eco")), ("combat", ptxt("combat")), ("intel", s("grp_intel")), ("wrecks", ptxt("wrecks")),
                  ("cover", ptxt("cover_and_infantry")), ("terrain", ptxt("craters_and_terraforming")), ("points", ptxt("control_points_mode"))]

        def rule_value(prefix, rest):
            for cand in (rest, f"{prefix}_{rest}"):
                if cand in r and not isinstance(r[cand], (dict, list)):
                    return cand, r[cand]
            if "_" in rest:
                a, b = rest.split("_", 1)
                if isinstance(r.get(a), dict) and b in r[a]:
                    return f"{a}.{b}", r[a][b]
            return None, None
        numrows = ""
        for prefix, title in groups:
            rows = ""
            for k in pr_en:
                if not k.startswith(prefix + "_") or k.endswith("_tip"):
                    continue
                key, v = rule_value(prefix, k[len(prefix) + 1:])
                if key is None or isinstance(v, bool):
                    continue
                rows += f'<tr><th>{esc(ptxt(k))}<br><code>{key}</code></th><td>{fmt(v, 3)}</td><td>{esc(ptxt(k + "_tip"))}</td></tr>'
            if rows:
                numrows += f'<tr class="grp"><th colspan="3">{esc(title)}</th></tr>' + rows
        feats = "".join(
            f'<tr><td>{esc(f["name"])}</td><td>{s("feat_" + f["class"])}</td><td>{fmt(f["mass"], 2)}</td><td>{fmt(f["energy"])}</td><td>{fmt(f["hp"])}</td><td>{fmt(f.get("cover", {"pine": 0.3, "broadleaf": 0.35, "bush": 0.15, "rock": 0.65}.get(f["shape"], 0)) * 100)}%</td></tr>'
            for f in r.get("features", []))
        weather = ""
        for w in r.get("weather", []):
            nm = d.data_text(lang, f"weather.{w['id']}.name", w["name"])
            ds = d.data_text(lang, f"weather.{w['id']}.desc", w.get("desc", ""))
            eff = [f"{esc(ptxt('weather_' + k))} ×{fmt(w[k], 2)}" for k in ("vision", "binoculars", "spotting", "spread", "speed", "radar") if k in w]
            weather += f'<tr><th>{esc(nm)}</th><td>{esc(ds)}</td><td class="small">{" · ".join(eff)}</td></tr>'
        sec = lambda t, hid: f'<h2 id="{hid}">{t}<a class="anchor" href="#{hid}">#</a></h2>'
        body = f"""
<div class="wrap withside toc-only">
  <aside class="side"><div class="sidein"><h4>{s('on_this_page')}</h4>
    <a href="#armor">{s('mech_armor')}</a><a href="#damage-types">{s('mech_dt')}</a><a href="#angle">{s('mech_angle')}</a>
    <a href="#splash">{s('mech_splash')}</a><a href="#cover">{s('mech_cover')}</a><a href="#switches">{s('mech_switches')}</a>
    <a href="#numbers">{s('mech_numbers')}</a><a href="#features">{s('mech_features')}</a><a href="#weather">{s('mech_weather')}</a></div></aside>
  <article class="doc">
    <div class="pagehead"><h1>{s('nav_mechanics')}</h1><p class="lead">{s('mech_lead')}</p></div>
    {sec(s('mech_armor'), 'armor')}
    <p>{s('mech_armor_text')}</p>
    <div class="tbl"><table class="grid armor"><thead><tr><th></th>{''.join(f'<th>{esc(dt)}</th>' for dt in dts)}<th>{s('col_units')}</th></tr></thead><tbody>{''.join(arows)}</tbody></table></div>
    {sec(s('mech_dt'), 'damage-types')}
    <div class="tbl"><table class="kv3 dtt"><tbody>{dtrows}</tbody></table></div>
    {sec(s('mech_angle'), 'angle')}
    <p>{s('mech_angle_text', fmt(r['armor_front'] * 100), fmt(r['armor_side'] * 100), fmt(r['armor_rear'] * 100))}</p>
    {self.demo_html(p, 'armor-angle')}
    {sec(s('mech_splash'), 'splash')}
    <p>{s('mech_splash_text', fmt(r['splash_direct'] * 100), fmt(r['splash_armored'] * 100))}</p>
    {sec(s('mech_cover'), 'cover')}
    <p>{s('mech_cover_text', fmt(r['wreck_cover'] * 100), fmt(r['cover_grace']))}</p>
    {sec(s('mech_switches'), 'switches')}
    <p>{s('mech_switches_text')}</p>
    <div class="tbl"><table class="kv3"><tbody>{swrows}</tbody></table></div>
    {sec(s('mech_numbers'), 'numbers')}
    <div class="tbl"><table class="kv3"><tbody>{numrows}</tbody></table></div>
    {sec(s('mech_features'), 'features')}
    <div class="tbl"><table class="grid"><thead><tr><th>{s('col_name')}</th><th>{s('col_class')}</th><th>{s('col_mass')}</th><th>{s('col_energy')}</th><th>{s('col_hp')}</th><th>{s('col_cover')}</th></tr></thead><tbody>{feats}</tbody></table></div>
    {sec(s('mech_weather'), 'weather')}
    <div class="tbl"><table class="kv3"><tbody>{weather}</tbody></table></div>
  </article>
</div>"""
        self.write(p.path, self.layout(p, s("nav_mechanics"), body, "mechanics"))

    def changelog(self, lang):
        p = Page(self, lang, f"{lang}/changelog.html")
        src = read(ROOT / "CHANGELOG.md")
        src = src[src.find("\n## "):] if "\n## " in src else src
        html_, heads = markdown(src, p)
        toc = "".join(f'<a href="#{hid}">{esc(t)}</a>' for lvl, hid, t, _ in heads if lvl == 2)
        note = f'<p class="note">{p.s("changelog_en")}</p>' if lang != "en" else ""
        body = f"""
<div class="wrap withside toc-only">
  <aside class="side"><div class="sidein"><h4>{p.s('versions')}</h4>{toc}</div></aside>
  <article class="doc changelog">
    <div class="pagehead"><h1>{p.s('nav_changelog')}</h1></div>
    {note}{html_}
  </article>
</div>"""
        self.write(p.path, self.layout(p, p.s("nav_changelog"), body, "changelog"))


def mul_cls(v):
    if v >= 1.25:
        return "mx"
    if v >= 0.95:
        return "m1"
    if v >= 0.6:
        return "m2"
    if v >= 0.3:
        return "m3"
    return "m4"


def read(p):
    return Path(p).read_text(encoding="utf-8") if Path(p).exists() else ""


def fetch_release():
    """Latest release: tag, date, and per platform the archive's name, URL and size."""
    url = f"https://api.github.com/repos/{REPO}/releases/latest"
    req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "longrange-site-build"})
    tok = os.environ.get("GITHUB_TOKEN")
    if tok:
        req.add_header("Authorization", f"Bearer {tok}")
    try:
        with urllib.request.urlopen(req, timeout=20) as f:
            rel = json.load(f)
    except Exception as e:
        print(f"warning: no release info ({e}); download links point at releases/latest", file=sys.stderr)
        return None
    out = {"tag": rel["tag_name"], "date": (rel.get("published_at") or "")[:10]}
    for a in rel.get("assets", []):
        n = a["name"]
        if n.endswith("-windows-x86_64.zip"):
            out["windows"] = {"name": n, "url": a["browser_download_url"], "size": a["size"]}
        elif n.endswith("-linux-x86_64.tar.gz"):
            out["linux"] = {"name": n, "url": a["browser_download_url"], "size": a["size"]}
    return out


def main():
    args = sys.argv[1:]
    out = ROOT / "_site"
    if "--out" in args:
        out = Path(args[args.index("--out") + 1]).resolve()
    Site(out, "--offline" in args).build()


if __name__ == "__main__":
    main()
