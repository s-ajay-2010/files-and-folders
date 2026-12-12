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


RENDERED = {".md": "Markdown", ".markdown": "Markdown", ".mdown": "Markdown", ".mkd": "Markdown",
            ".json": "JSON", ".geojson": "JSON", ".csv": "CSV", ".tsv": "TSV"}


def rendered_kind(filename):
    """'Markdown', 'JSON', 'CSV' or 'TSV' when the file has a rendered form, else None."""
    return RENDERED.get(os.path.splitext(filename)[1].lower())


def render(text, filename, height, width=80, rendered=True):
    """Rich lines for a text file (at most height lines).

    rendered: show Markdown rendered, JSON pretty-printed and CSV/TSV as a
    table; False shows the raw source (still highlighted)."""
    text = text[:MAX_CHARS]
    ext = os.path.splitext(filename)[1].lower()
    kind = RENDERED.get(ext) if rendered else None
    if kind in ("CSV", "TSV"):  # before expanding tabs: TSV is split on them
        return csv_table(text, width, height, "\t" if kind == "TSV" else None)
    text = text.expandtabs(4)
    if kind == "Markdown":
        from .markdown import render as render_md
        return render_md(text, width, height)
    if kind == "JSON":
        try:
            text = json.dumps(json.loads(text), indent=2, ensure_ascii=False)
        except ValueError:
            pass  # not valid JSON (or cut off): highlight it as it is
    lines = _pygments(text, filename, height)
    if lines is None:
        lines = _builtin(text, ext, height)
    return lines


def csv_table(text, width, height, delimiter=None):
    """CSV / TSV as an aligned table (header row in bold)."""
    import csv
    sample = text[:8192]
    if delimiter is None:
        try:
            delimiter = csv.Sniffer().sniff(sample, delimiters=",;\t|").delimiter
        except csv.Error:
            delimiter = ","
    rows = []
    for row in csv.reader(text.splitlines(), delimiter=delimiter):
        rows.append(row)
        if len(rows) >= max(2, (height or 10_000)):
            break
    if not rows:
        return []
    from .markdown import table
    try:
        header = csv.Sniffer().has_header(sample)
    except csv.Error:
        header = True
    return table(rows, width, header=header, render_inline=False)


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

_ROLES = {}  # token type -> role; a file has ~10,000 tokens but only a few dozen types


def _role(ttype):
    """Map a Pygments token type to a theme role."""
    role = _ROLES.get(ttype)
    if role is None:
        role = _ROLES[ttype] = _find_role(ttype)
    return role


def _find_role(ttype):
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
