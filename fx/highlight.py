"""Coloured text previews: syntax highlighting, pretty JSON, rendered Markdown.

Every function returns "rich lines": a list of lines, each a list of
(text, theme role) segments. Pygments is used when installed; otherwise a
small built-in highlighter covers common languages. No curses here."""

import json
import os
import re

MAX_CHARS = 200_000

# ---------------------------------------------------------------------------
# entry point
# ---------------------------------------------------------------------------


def render(text, filename, height):
    """Rich lines for a text file's preview (at most height lines)."""
    text = text[:MAX_CHARS].expandtabs(4)
    ext = os.path.splitext(filename)[1].lower()
    if ext in (".md", ".markdown", ".mdown"):
        return markdown(text, height)
    if ext in (".json", ".geojson", ".ipynb"):
        try:
            text = json.dumps(json.loads(text), indent=2, ensure_ascii=False)
        except ValueError:
            pass  # not valid JSON (or cut off): highlight it as it is
    lines = _pygments(text, filename, height)
    if lines is None:
        lines = _builtin(text, ext, height)
    return lines


def plain(text, height):
    return [[(line, "text")] for line in text.splitlines()[:height]]


def split_lines(segments, height):
    """[(text, role)] spanning newlines -> rich lines."""
    lines, current = [], []
    for text, role in segments:
        parts = text.split("\n")
        for i, part in enumerate(parts):
            if i:
                lines.append(current)
                current = []
                if len(lines) >= height:
                    return lines
            if part:
                current.append((part, role))
    if current and len(lines) < height:
        lines.append(current)
    return lines


# ---------------------------------------------------------------------------
# Pygments
# ---------------------------------------------------------------------------

def _role(ttype):
    """Map a Pygments token type to a theme role."""
    from pygments import token as T
    if ttype in T.Comment:
        return "syn_comment"
    if ttype in T.String or ttype in T.Literal.String:
        return "syn_string"
    if ttype in T.Number or ttype in T.Literal.Number or ttype in T.Name.Constant:
        return "syn_number"
    if ttype in T.Keyword.Type or ttype in T.Name.Builtin or ttype in T.Name.Class:
        return "syn_type"
    if ttype in T.Keyword or ttype in T.Generic.Heading or ttype in T.Name.Tag:
        return "syn_keyword"
    if ttype in T.Name.Function or ttype in T.Name.Decorator or ttype in T.Name.Attribute:
        return "syn_func"
    return "text"


_LEXERS = {}  # extension (or whole name, e.g. Makefile) -> lexer or None
_LEXER_LOCK = __import__("threading").Lock()


def _lexer_for(filename):
    """Pygments' lookup scans every lexer's patterns (~65 ms), so do it once per type."""
    base = os.path.basename(filename)
    ext = os.path.splitext(base)[1].lower()
    key = ext or base
    with _LEXER_LOCK:
        if key not in _LEXERS:
            from pygments.lexers import get_lexer_for_filename
            from pygments.util import ClassNotFound
            try:
                _LEXERS[key] = get_lexer_for_filename(base, stripnl=False, ensurenl=False)
            except ClassNotFound:
                _LEXERS[key] = None
        return _LEXERS[key]


def _pygments(text, filename, height):
    try:
        import pygments  # noqa: F401
    except ImportError:
        return None
    lexer = _lexer_for(filename)
    if lexer is None:
        return None
    # only lex what will be shown (plus a little, so multi-line strings start right)
    head = "\n".join(text.split("\n")[:height + 50])
    return split_lines(((v, _role(t)) for t, v in lexer.get_tokens(head)), height)


# ---------------------------------------------------------------------------
# built-in fallback
# ---------------------------------------------------------------------------

_KEYWORDS = {
    "py": "and as assert async await break class continue def del elif else except finally for from "
          "global if import in is lambda nonlocal not or pass raise return try while with yield None True False",
    "js": "async await break case catch class const continue default delete do else export extends finally "
          "for function if import in instanceof let new return switch this throw try typeof var void while "
          "yield null true false undefined interface type enum implements",
    "sh": "if then else elif fi for while until do done case esac in function return local export "
          "set unset echo exit source",
    "c": "auto break case char const continue default do double else enum extern float for goto if int "
         "long register return short signed sizeof static struct switch typedef union unsigned void volatile "
         "while class public private protected namespace template typename new delete bool true false nullptr",
    "go": "break case chan const continue default defer else fallthrough for func go goto if import "
          "interface map package range return select struct switch type var nil true false",
    "rs": "as async await break const continue crate else enum extern false fn for if impl in let loop match "
          "mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
    "java": "abstract boolean break byte case catch char class continue default do double else enum extends "
            "final finally float for if implements import instanceof int interface long new package private "
            "protected public return short static super switch this throw throws try void while null true false",
}
_LANG = {".py": "py", ".pyw": "py", ".js": "js", ".mjs": "js", ".ts": "js", ".tsx": "js", ".jsx": "js",
         ".sh": "sh", ".bash": "sh", ".zsh": "sh", ".fish": "sh", ".c": "c", ".h": "c", ".cc": "c",
         ".cpp": "c", ".hpp": "c", ".go": "go", ".rs": "rs", ".java": "java", ".kt": "java", ".json": "js"}
_COMMENT = {"py": "#", "sh": "#"}

_TOKEN = re.compile(r'''(?P<comment>\#[^\n]*|//[^\n]*|/\*.*?\*/)
                       |(?P<string>"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`[^`]*`)
                       |(?P<number>\b\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?\b|\b0x[0-9a-fA-F]+\b)
                       |(?P<word>[A-Za-z_][A-Za-z0-9_]*)(?P<call>\s*\()?''', re.X | re.S)


def _builtin(text, ext, height):
    lang = _LANG.get(ext)
    if lang is None:
        return plain(text, height)
    keywords = set(_KEYWORDS[lang].split())
    line_comment = _COMMENT.get(lang, "//")
    head = "\n".join(text.split("\n")[:height + 5])
    segments, pos = [], 0
    for m in _TOKEN.finditer(head):
        if m.start() > pos:
            segments.append((head[pos:m.start()], "text"))
        value = m.group(0)
        if m.group("comment") is not None:
            comment = m.group("comment")
            if comment.startswith(("#", "//")) and not comment.startswith(line_comment):
                segments.append((comment[:1], "text"))  # e.g. '#' in C or '//' in Python
                pos = m.start() + 1
                continue
            segments.append((value, "syn_comment"))
        elif m.group("string") is not None:
            segments.append((value, "syn_string"))
        elif m.group("number") is not None:
            segments.append((value, "syn_number"))
        else:
            word = m.group("word")
            role = "syn_keyword" if word in keywords else ("syn_func" if m.group("call") else "text")
            segments.append((word, role))
            if m.group("call"):
                segments.append((m.group("call"), "text"))
        pos = m.end()
    segments.append((head[pos:], "text"))
    return split_lines(segments, height)


# ---------------------------------------------------------------------------
# Markdown
# ---------------------------------------------------------------------------

_INLINE = re.compile(r"(`[^`]+`)|(\*\*[^*]+\*\*|__[^_]+__)|(\*[^*\s][^*]*\*|_[^_\s][^_]*_)|(\[[^\]]+\]\([^)]+\))")


def _inline(line, base="text"):
    out, pos = [], 0
    for m in _INLINE.finditer(line):
        if m.start() > pos:
            out.append((line[pos:m.start()], base))
        code, bold, italic, link = m.groups()
        if code:
            out.append((code[1:-1], "syn_string"))
        elif bold:
            out.append((bold[2:-2], "syn_keyword"))
        elif italic:
            out.append((italic[1:-1], "syn_type"))
        else:
            label, url = re.match(r"\[([^\]]+)\]\(([^)]+)\)", link).groups()
            out += [(label, "syn_func"), (f" ({url})", "dim")]
        pos = m.end()
    if pos < len(line):
        out.append((line[pos:], base))
    return out


def markdown(text, height):
    lines, in_code = [], False
    for raw in text.splitlines():
        if len(lines) >= height:
            break
        stripped = raw.strip()
        if stripped.startswith(("```", "~~~")):
            in_code = not in_code
            lang = stripped[3:].strip()
            if in_code and lang:
                lines.append([(f"  {lang}", "dim")])
            continue
        if in_code:
            lines.append([("  " + raw, "syn_string")])
            continue
        m = re.match(r"(#{1,6})\s+(.*)", stripped)
        if m:
            level, title = len(m.group(1)), m.group(2).rstrip("#").strip()
            lines.append([(title.upper() if level == 1 else title, "syn_keyword")])
            if level <= 2:
                lines.append([("─" * min(len(title), 60), "dim")])
            continue
        if re.fullmatch(r"[-*_]{3,}", stripped):
            lines.append([("─" * 40, "dim")])
            continue
        m = re.match(r"(\s*)([-*+]|\d+[.)])\s+(\[[ xX]\]\s+)?(.*)", raw)
        if m:
            indent, bullet, box, rest = m.groups()
            mark = "•" if bullet in "-*+" else bullet
            if box:
                mark = "☑" if box.strip("[] ").lower() == "x" else "☐"
            lines.append([(indent + mark + " ", "syn_number")] + _inline(rest))
            continue
        if stripped.startswith(">"):
            lines.append([("│ ", "dim")] + _inline(stripped.lstrip("> "), "syn_comment"))
            continue
        lines.append(_inline(raw))
    return lines
