"""Reading INI files, and updating them without losing the user's comments."""

import configparser
import os
import re


def read(path, warnings):
    """Parse an INI file. Problems are appended to warnings, never raised."""
    cp = configparser.ConfigParser(delimiters=("=",), interpolation=None,
                                   inline_comment_prefixes=(";",))
    cp.optionxform = str  # keep case: 'G' and 'g' are different keys
    if os.path.exists(path):
        try:
            cp.read(path, encoding="utf-8")
        except (configparser.Error, OSError, UnicodeDecodeError) as e:
            warnings.append(f"{os.path.basename(path)}: {e}")
    return cp


def _split_sections(lines):
    """[(header line or None, [body lines])]"""
    sections = [(None, [])]
    for line in lines:
        if re.match(r"\s*\[[^\]]+\]", line):
            sections.append((line, []))
        else:
            sections[-1][1].append(line)
    return sections


def _is_setting(line):
    return bool(re.match(r"\s*[^=;#\s\[][^=]*=", line))


def _name(header):
    return header.strip()[1:].split("]")[0].strip()


def update(path, section, values=None, replace=False, drop=False):
    """Change one section of an INI file in place.

    values:  {key: value} to set (existing lines are replaced in place)
    replace: the section's body becomes exactly these values
    drop:    remove the section
    Raises OSError."""
    lines = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
    sections = _split_sections(lines)
    values = dict(values or {})
    found = False
    out_sections = []
    for header, body in sections:
        if header is None or _name(header) != section:
            out_sections.append((header, body))
            continue
        found = True
        if drop:
            continue
        if replace:
            body = [f"{k} = {v}" for k, v in values.items()] + [""]
        else:
            pending = dict(values)
            new_body = []
            for line in body:
                m = re.match(r"\s*([^=;#\s][^=]*?)\s*=", line)
                if m and m.group(1) in pending:
                    key = m.group(1)
                    new_body.append(f"{key} = {pending.pop(key)}")
                else:
                    new_body.append(line)
            # add the rest right after the last setting, so comments that
            # introduce the next section stay with it
            last = max((i for i, line in enumerate(new_body) if _is_setting(line)), default=-1)
            new_body[last + 1:last + 1] = [f"{k} = {v}" for k, v in pending.items()]
            if new_body and _is_setting(new_body[-1]):
                new_body.append("")  # blank line before the next section
            body = new_body
        out_sections.append((header, body))
    if not found and not drop:
        if out_sections and out_sections[-1][1] and out_sections[-1][1][-1].strip():
            out_sections[-1][1].append("")
        out_sections.append((f"[{section}]", [f"{k} = {v}" for k, v in values.items()] + [""]))

    out = []
    for header, body in out_sections:
        if header is not None:
            out.append(header)
        out.extend(body)
    while out and not out[-1].strip():
        out.pop()
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
