"""Render Markdown (CommonMark + GitHub extras) to rich lines for the terminal.

Output: a list of lines, each a list of (text, role) segments. A role is a
theme role, optionally with '+bold', '+italic', '+underline' or '+dim'
(e.g. 'text+bold'), which ui.put_row turns into curses attributes.

Covers: ATX and setext headings, paragraphs (word-wrapped to the width,
with hard breaks), emphasis/strong/strikethrough/code spans, links, images
and autolinks, nested bullet / numbered / task lists, nested blockquotes,
fenced and indented code (highlighted by language), GitHub tables,
horizontal rules, YAML front matter and HTML comments. No curses here."""

import re

BULLETS = ["•", "◦", "▪", "-"]

# Checkboxes and the image mark: Nerd Font icons when the terminal font has
# them (icons on), plain ASCII otherwise; ☐ ☑ ▣ are missing from many fonts.
GLYPHS = {"todo": "[ ]", "done": "[x]", "image": "[img]"}
NERD_GLYPHS = {"todo": "\uf096", "done": "\uf14a", "image": "\uf03e"}


def use_nerd_font(on):
    GLYPHS.update(NERD_GLYPHS if on else {"todo": "[ ]", "done": "[x]", "image": "[img]"})

# ---------------------------------------------------------------------------
# wrapping rich text
# ---------------------------------------------------------------------------


def _tokens(segments):
    """Split segments into words, spaces and hard breaks, keeping roles."""
    out = []
    for text, role in segments:
        for part in re.split(r"(\n| +)", text):
            if part:
                out.append((part, role))
    return out


def wrap(segments, width, first=(), rest=()):
    """Word-wrap segments to width. first/rest: prefix segments for the first
    line and for continuation lines (e.g. a bullet and its hanging indent)."""
    first, rest = list(first), list(rest)
    width = max(8, width)
    lines, line = [], list(first)
    used = sum(len(t) for t, _ in first)
    start = used
    for text, role in _tokens(segments):
        if text == "\n":
            lines.append(line)
            line, used = list(rest), sum(len(t) for t, _ in rest)
            start = used
            continue
        if text.isspace():
            if used > start and used < width:
                line.append((" ", role))
                used += 1
            continue
        while used + len(text) > width and used > start:  # move the word to a new line
            while line and line[-1][0] == " ":
                line.pop()
            lines.append(line)
            line, used = list(rest), sum(len(t) for t, _ in rest)
            start = used
        while used + len(text) > width:  # a word longer than the line: split it
            room = max(1, width - used)
            line.append((text[:room], role))
            lines.append(line)
            text = text[room:]
            line, used = list(rest), sum(len(t) for t, _ in rest)
            start = used
        line.append((text, role))
        used += len(text)
    while line and line[-1][0] == " ":
        line.pop()
    lines.append(line)
    return lines


def with_mods(role, *mods):
    parts = role.split("+")
    return "+".join([parts[0]] + sorted(set(parts[1:]) | {m for m in mods if m}))


# ---------------------------------------------------------------------------
# inline
# ---------------------------------------------------------------------------

_LINK = re.compile(r"\[((?:[^\[\]]|\[[^\]]*\])*)\]\(\s*<?([^)\s>]*)>?(?:\s+[\"'][^\"']*[\"'])?\s*\)")
_REFLINK = re.compile(r"\[([^\]]+)\]\[([^\]]*)\]")
_IMAGE = re.compile(r"!\[([^\]]*)\]\(\s*<?([^)\s>]*)>?(?:\s+[\"'][^\"']*[\"'])?\s*\)")
_AUTOLINK = re.compile(r"<((?:https?|ftp|mailto):[^>\s]+)>")
_BARE_URL = re.compile(r"https?://[^\s<>()]+[^\s<>().,;:!?'\"]")
_TAG = re.compile(r"</?[A-Za-z][^>]*>")
_ESCAPABLE = set("\\`*_{}[]()#+-.!|~<>\"'")


def inline(text, role="text", links=True):
    """Inline Markdown -> segments. role is the base role for plain text."""
    out = []
    stack = []  # active modifiers: 'bold', 'italic', 'strike'
    buf = []

    def cur():
        mods = ["bold" if "bold" in stack else "", "italic" if "italic" in stack else "",
                "dim" if "strike" in stack else ""]
        return with_mods(role, *mods)

    def flush():
        if buf:
            out.append(("".join(buf), cur()))
            buf.clear()

    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == "\\" and i + 1 < n and text[i + 1] in _ESCAPABLE:
            buf.append(text[i + 1])
            i += 2
            continue
        if c == "`":
            run = re.match(r"`+", text[i:]).end()
            close = text.find("`" * run, i + run)
            if close != -1:
                flush()
                code = text[i + run:close]
                if code.startswith(" ") and code.endswith(" ") and code.strip():
                    code = code[1:-1]
                out.append((code, "syn_string"))
                i = close + run
                continue
        if c == "!" and text.startswith("![", i):
            m = _IMAGE.match(text, i)
            if m:
                flush()
                out.append((GLYPHS["image"] + " " + (m.group(1) or "image"), with_mods("syn_type", "italic")))
                i = m.end()
                continue
        if c == "[":
            m = _LINK.match(text, i)
            if m:
                flush()
                label = inline(m.group(1), "syn_func", links=False)
                out += [(t, with_mods(r, "underline")) for t, r in label]
                url = m.group(2)
                plain_label = "".join(t for t, _ in label)
                if links and url and url != plain_label and not url.startswith("#"):
                    short = url if len(url) <= 48 else url[:45] + "…"
                    out.append((f" ({short})", "dim"))
                i = m.end()
                continue
            m = _REFLINK.match(text, i)
            if m:
                flush()
                out += [(t, with_mods(r, "underline")) for t, r in inline(m.group(1), "syn_func", False)]
                i = m.end()
                continue
        if c == "<":
            m = _AUTOLINK.match(text, i)
            if m:
                flush()
                out.append((m.group(1).removeprefix("mailto:"), with_mods("syn_func", "underline")))
                i = m.end()
                continue
            m = _TAG.match(text, i)
            if m:
                flush()
                if re.match(r"<br\s*/?>", m.group(0), re.I):
                    out.append(("\n", cur()))
                i = m.end()
                continue
        if c == "h" and links and text.startswith(("http://", "https://"), i):
            m = _BARE_URL.match(text, i)
            if m:
                flush()
                out.append((m.group(0), with_mods("syn_func", "underline")))
                i = m.end()
                continue
        if c in "*_~":
            run = re.match(r"\*+|_+|~+", text[i:]).group(0)
            kind = {"*": None, "_": None, "~": "strike"}[c]
            before = text[i - 1] if i else " "
            after = text[i + len(run)] if i + len(run) < n else " "
            if c == "_" and before.isalnum() and after.isalnum():
                buf.append(run)  # snake_case_words are not emphasis
                i += len(run)
                continue
            if c == "~" and len(run) != 2:
                buf.append(run)
                i += len(run)
                continue
            marks = ["strike"] if kind == "strike" else (["bold", "italic"] if len(run) >= 3 else
                                                         ["bold"] if len(run) == 2 else ["italic"])
            closing = all(m in stack for m in marks) and not before.isspace()
            opening = not after.isspace() and text.find(run, i + len(run)) != -1
            if closing or opening:
                flush()
                for m in marks:
                    if not closing:
                        stack.append(m)
                    elif m in stack:
                        stack.remove(m)
                i += len(run)
                continue
            buf.append(run)
            i += len(run)
            continue
        buf.append(c)
        i += 1
    flush()
    return [(t, r) for t, r in out if t]


# ---------------------------------------------------------------------------
# code blocks
# ---------------------------------------------------------------------------

def code_block(lines, lang, width):
    """Highlighted code with a bar on the left; long lines are cut, not wrapped."""
    text = "\n".join(lines)
    rich = None
    if lang:
        try:
            from pygments.lexers import get_lexer_by_name
            from pygments.util import ClassNotFound
            from .highlight import _role, split_lines
            try:
                lexer = get_lexer_by_name(lang.split()[0].lower(), stripnl=False, ensurenl=False)
                rich = split_lines(((v, _role(t)) for t, v in lexer.get_tokens(text)), len(lines) + 1)
            except ClassNotFound:
                pass
        except ImportError:
            pass
    if rich is None:
        rich = [[(l, "syn_string")] for l in lines]
    while len(rich) < len(lines):
        rich.append([])
    out = []
    if lang:
        out.append([("▎ ", "border"), (lang.split()[0], with_mods("dim", "italic"))])
    for line in rich[:len(lines)]:
        out.append([("▎ ", "border")] + [(t.expandtabs(4), r) for t, r in line])
    return out


# ---------------------------------------------------------------------------
# tables
# ---------------------------------------------------------------------------

def _cells(line):
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|") and not s.endswith("\\|"):
        s = s[:-1]
    return [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", s)]


def table(rows, width, aligns=None, header=True, render_inline=True):
    """Rows of cell strings -> box-drawn rich lines fitted to width."""
    if not rows:
        return []
    ncols = max(len(r) for r in rows)
    rows = [r + [""] * (ncols - len(r)) for r in rows]
    aligns = (aligns or []) + ["left"] * ncols
    cells = [[inline(c) if render_inline else [(c, "text")] for c in r] for r in rows]
    plain = [[ "".join(t for t, _ in c) for c in r] for r in cells]
    widths = [max(1, max(len(r[i]) for r in plain)) for i in range(ncols)]
    budget = max(ncols, width - (3 * ncols + 1))  # 3 = the border and padding around each cell
    while sum(widths) > budget:  # shrink the widest column until it fits
        k = widths.index(max(widths))
        if widths[k] <= 1:
            break
        widths[k] -= 1

    def border(left, mid, right):
        return [(left + mid.join("─" * (w + 2) for w in widths) + right, "border")]

    def row(r, bold):
        segs = [("│", "border")]
        for i, cell in enumerate(r):
            text = "".join(t for t, _ in cell)
            w = widths[i]
            if len(text) > w:  # cut, keeping the first segment's role
                cell = [(text[:w - 1] + "…", cell[0][1] if cell else "text")]  # exactly w wide
                text = cell[0][0]
            pad = w - len(text)
            left = pad // 2 if aligns[i] == "center" else (pad if aligns[i] == "right" else 0)
            segs.append((" " + " " * left, "text"))
            segs += [(t, with_mods(r_, "bold") if bold else r_) for t, r_ in cell]
            segs.append((" " * (pad - left) + " ", "text"))
            segs.append(("│", "border"))
        return segs

    out = [border("┌", "┬", "┐")]
    for k, r in enumerate(cells):
        out.append(row(r, header and k == 0))
        if header and k == 0 and len(cells) > 1:
            out.append(border("├", "┼", "┤"))
    out.append(border("└", "┴", "┘"))
    return out


_TABLE_SEP = re.compile(r"^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$")


def _aligns(sep):
    out = []
    for c in _cells(sep):
        out.append("center" if c.startswith(":") and c.endswith(":") else
                   "right" if c.endswith(":") else "left")
    return out


# ---------------------------------------------------------------------------
# blocks
# ---------------------------------------------------------------------------

_HEADING = re.compile(r"^ {0,3}(#{1,6})(?:\s+(.*?))?(?:\s+#+)?\s*$")
_HR = re.compile(r"^ {0,3}([-*_])(\s*\1){2,}\s*$")
_FENCE = re.compile(r"^( {0,3})(`{3,}|~{3,})\s*([^`]*)$")
_LIST = re.compile(r"^( {0,3})([-*+]|\d{1,9}[.)])(\s+|$)(.*)$")
_QUOTE = re.compile(r"^ {0,3}> ?(.*)$")
_TASK = re.compile(r"^\[([ xX])\]\s+(.*)$")


def render(text, width=80, height=None):
    """Markdown text -> rich lines (at most height lines when given)."""
    lines = text.expandtabs(4).split("\n")
    out = _blocks(lines, max(20, width), 0)
    while out and not out[-1]:
        out.pop()
    return out[:height] if height else out


def _blank(out):
    if out and out[-1]:
        out.append([])


def _blocks(lines, width, depth):
    out = []
    i, n = 0, len(lines)
    # YAML front matter
    if depth == 0 and lines and lines[0].strip() == "---":
        for j in range(1, min(n, 200)):
            if lines[j].strip() in ("---", "..."):
                for l in lines[1:j]:
                    out.append([(l, with_mods("dim", "italic"))])
                out.append([("─" * min(width, 40), "border")])
                i = j + 1
                break
    para = []

    def end_para():
        if para:
            segs = inline(" ".join(p.strip() if not p.endswith("  ") else p.strip() + "\n" for p in para)
                          .replace("\\\n", "\n").replace("\\ ", "\n "))
            out.extend(wrap(segs, width))
            out.append([])
            para.clear()

    while i < n:
        line = lines[i]
        stripped = line.strip()
        if not stripped:
            end_para()
            i += 1
            continue
        if stripped.startswith("<!--"):  # HTML comment: hidden
            end_para()
            while i < n and "-->" not in lines[i]:
                i += 1
            i += 1
            continue
        m = _FENCE.match(line)
        if m:
            end_para()
            fence, lang = m.group(2), m.group(3).strip()
            body = []
            i += 1
            while i < n and not lines[i].strip().startswith(fence[0] * len(fence)):
                body.append(lines[i][len(m.group(1)):] if lines[i].startswith(m.group(1)) else lines[i])
                i += 1
            i += 1
            out.extend(code_block(body, lang, width))
            out.append([])
            continue
        if line.startswith("    ") and not para:  # indented code
            body = []
            while i < n and (lines[i].startswith("    ") or not lines[i].strip()):
                body.append(lines[i][4:])
                i += 1
            while body and not body[-1].strip():
                body.pop()
            out.extend(code_block(body, "", width))
            out.append([])
            continue
        m = _HEADING.match(line)
        if m:
            end_para()
            _heading(out, len(m.group(1)), m.group(2) or "", width)
            i += 1
            continue
        if para and i + 0 < n and re.match(r"^ {0,3}(=+|-+)\s*$", line):  # setext heading
            title = " ".join(p.strip() for p in para)
            para.clear()
            _heading(out, 1 if stripped[0] == "=" else 2, title, width)
            i += 1
            continue
        if _HR.match(line):
            end_para()
            out.append([("─" * width, "border")])
            out.append([])
            i += 1
            continue
        if "|" in line and i + 1 < n and _TABLE_SEP.match(lines[i + 1]) and "-" in lines[i + 1]:
            end_para()
            rows = [_cells(line)]
            aligns = _aligns(lines[i + 1])
            i += 2
            while i < n and "|" in lines[i] and lines[i].strip():
                rows.append(_cells(lines[i]))
                i += 1
            out.extend(table(rows, width, aligns))
            out.append([])
            continue
        m = _QUOTE.match(line)
        if m:
            end_para()
            body = []
            while i < n and lines[i].strip():
                q = _QUOTE.match(lines[i])
                body.append(q.group(1) if q else lines[i])  # lazy continuation
                i += 1
            inner = _blocks(body, width - 2, depth + 1)
            while inner and not inner[-1]:
                inner.pop()
            for l in inner:
                out.append([("│ ", "syn_comment")] + [(t, with_mods(r, "italic") if r == "text" else r)
                                                      for t, r in l])
            out.append([])
            continue
        m = _LIST.match(line)
        if m and (not para or m.group(4).strip()):
            end_para()
            i = _list(lines, i, width, depth, out)
            continue
        para.append(line)
        i += 1
    end_para()
    return out


def _heading(out, level, title, width):
    segs = inline(title, "syn_keyword")
    segs = [(t, with_mods(r, "bold")) for t, r in segs]
    if level == 1:
        segs = [(t.upper(), r) for t, r in segs]
    _blank(out)
    out.extend(wrap(segs, width))
    if level <= 2:
        length = min(width, max(1, sum(len(t) for t, _ in segs)))
        out.append([(("━" if level == 1 else "─") * length, "syn_keyword" if level == 1 else "border")])
    out.append([])


def _list(lines, i, width, depth, out):
    """Render a list starting at lines[i]; returns the index after it."""
    n = len(lines)
    first = _LIST.match(lines[i])
    base_indent = len(first.group(1))
    ordered = first.group(2)[0].isdigit()
    number = int(re.match(r"\d+", first.group(2)).group(0)) if ordered else 0
    loose = False
    while i < n:
        m = _LIST.match(lines[i])
        if not m or len(m.group(1)) != base_indent or m.group(2)[0].isdigit() != ordered:
            break
        content_indent = len(m.group(1)) + len(m.group(2)) + max(1, min(len(m.group(3)), 4))
        body = [m.group(4)]
        i += 1
        while i < n:
            l = lines[i]
            if not l.strip():
                # a blank line continues the item only if indented text follows
                if i + 1 < n and lines[i + 1].strip() and (len(lines[i + 1]) - len(lines[i + 1].lstrip())) >= content_indent:
                    body.append("")
                    loose = True
                    i += 1
                    continue
                break
            indent = len(l) - len(l.lstrip())
            m2 = _LIST.match(l)
            if m2 and len(m2.group(1)) <= base_indent:
                break
            if indent >= content_indent or not (m2 or _HEADING.match(l) or _FENCE.match(l) or _HR.match(l)):
                body.append(l[content_indent:] if indent >= content_indent else l.strip())
                i += 1
                continue
            break
        marker = f"{number}." if ordered else BULLETS[depth % len(BULLETS)]
        number += 1
        task = _TASK.match(body[0]) if body else None
        if task:
            done = task.group(1).lower() == "x"
            marker = GLYPHS["done"] if done else GLYPHS["todo"]
            body[0] = task.group(2)
        prefix_w = len(marker) + 1
        inner = _blocks(body, width - prefix_w - 1, depth + 1)
        if not loose:  # a tight list has no blank lines inside its items
            inner = [l for l in inner if l]
        while inner and not inner[-1]:
            inner.pop()
        if task and task.group(1).lower() == "x" and inner:
            inner[0] = [(t, with_mods(r, "dim")) for t, r in inner[0]]
        mark_role = "syn_number" if not task else ("git_new" if task.group(1).lower() == "x" else "dim")
        for k, l in enumerate(inner or [[]]):
            lead = [(marker + " ", mark_role)] if k == 0 else [(" " * prefix_w, "text")]
            out.append([(" ", "text")] + lead + l if l or k == 0 else [])
        if loose:
            out.append([])
        if i < n and not lines[i].strip():
            # blank line between items of the same list
            j = i
            while j < n and not lines[j].strip():
                j += 1
            m3 = _LIST.match(lines[j]) if j < n else None
            if m3 and len(m3.group(1)) == base_indent and m3.group(2)[0].isdigit() == ordered:
                i = j
                continue
            break
    if not loose:
        out.append([])
    return i
