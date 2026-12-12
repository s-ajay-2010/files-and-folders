"""PDF preview in the Files tab and a full-screen page viewer.

The preview shows page 1 as a picture (when the terminal can show pictures
and a page renderer is installed) or as text. Enter opens the viewer:
←/→ change page, t switches between page and text, j/k scroll text."""

from . import pdf
from .images import ImageResult
from .preview import text_lines


def page_mode_possible(explorer):
    return (explorer.cfg.image_previews and explorer.picture_mode() is not None and pdf.can_render())


def prefers_pages(explorer):
    """Show page pictures (rather than text) by default?

    'auto' only does so with real-pixel renderers: at character-block
    resolution the text on a page is a smudge, so text reads better."""
    setting = explorer.cfg.pdf_preview
    if setting == "text" or not page_mode_possible(explorer):
        return False
    return setting == "page" or explorer.picture_mode() in ("kitty", "iterm", "sixel")


def _info_line(info, page):
    parts = [f"PDF · page {page} of {info['pages'] or '?'}"]
    if info.get("title"):
        parts.append(info["title"])
    if info.get("author"):
        parts.append(info["author"])
    if info.get("encrypted"):
        parts.append("encrypted")
    return "  ·  ".join(parts)


def _text_job(entry, page, height):
    def job():
        src = entry.local_path()
        info = pdf.info(src)
        try:
            body, via = pdf.text(src, page, page)
            lines = text_lines(body.strip("\n"), height) if body.strip() else [
                ("(no text on this page; it may be a scan)", "dim")]
        except pdf.PDFError as e:
            lines, via = [(str(e), "dim")], "-"
        return ImageResult(info=_info_line(info, page) + f"  ·  text via {via}", lines=lines)
    return job


def draw_text(explorer, entry, page, y, x, cols, rows, scroll=0):
    """Info line + the page's text. Returns the number of text lines (for scrolling)."""
    ui = explorer.ui
    key = ("pdf-text", entry.path, entry.mtime, page)
    result = explorer.images.request(key, _text_job(entry, page, 10_000))
    if result is None:
        ui.put(y, x, "reading PDF…", ui.style("dim"), maxw=cols)
        return 0
    if result.error:
        ui.put(y, x, f"no preview: {result.error}", ui.style("dim"), maxw=cols)
        return 0
    ui.put(y, x, result.info, ui.style("dim"), maxw=cols)
    for r, (text, role) in enumerate(result.lines[scroll:scroll + rows - 2]):
        ui.put(y + 2 + r, x, text, ui.style(role), maxw=cols)
    return len(result.lines)


def draw_preview(explorer, entry, y, x, cols, rows):
    if prefers_pages(explorer):
        explorer.draw_picture(entry, y, x, cols, rows, page=1)
    else:
        draw_text(explorer, entry, 1, y, x, cols, rows)


def view(explorer, entry):
    """Full-screen viewer. Returns when the user presses another key."""
    ui = explorer.ui
    try:
        pages = max(1, pdf.info(entry.local_path())["pages"])
    except Exception as e:  # unreadable or not really a PDF
        explorer.error(f"Cannot open PDF: {e}")
        return
    page, scroll = 1, 0
    mode = "page" if prefers_pages(explorer) else "text"
    while True:
        busy, before = explorer.images.busy, explorer.images.version  # see Shell.run
        ui.begin_frame()
        ui.scr.erase()
        h, w = ui.size()
        ui.bar(0, f" {entry.name}   page {page}/{pages}   ({'page' if mode == 'page' else 'text'})", "header")
        total = 0
        if mode == "page":
            explorer.draw_picture(entry, 2, 0, w, h - 3, center=True, page=page)
        else:
            total = draw_text(explorer, entry, page, 2, 2, w - 4, h - 3, scroll)
        hint = " ←/→ page   g/G first/last   t page/text" + ("   j/k scroll" if mode == "text" else "") \
               + "   any other key: back"
        ui.bar(h - 1, hint, "status")
        ui.present()
        busy = busy or explorer.images.busy or explorer.images.version != before
        _, name = ui.read_key(150 if busy else None)
        if name in (None, "resize"):
            continue
        own = explorer.cfg.keymap.action(name)
        if name in ("right", "l", "space", "pgdn"):
            page, scroll = min(pages, page + 1), 0
        elif name in ("left", "h", "backspace", "pgup"):
            page, scroll = max(1, page - 1), 0
        elif name in ("g", "home"):
            page, scroll = 1, 0
        elif name in ("G", "end"):
            page, scroll = pages, 0
        elif name == "t":
            if mode == "text" and not page_mode_possible(explorer):
                explorer.error("Page pictures need picture previews on and poppler installed")
                continue
            mode = "text" if mode == "page" else "page"
        elif name in ("down", "j") or own == "down":
            if mode == "text":
                scroll = min(max(0, total - (h - 5)), scroll + 1)
            else:
                page, scroll = min(pages, page + 1), 0
        elif name in ("up", "k") or own == "up":
            if mode == "text":
                scroll = max(0, scroll - 1)
            else:
                page, scroll = max(1, page - 1), 0
        else:
            return
