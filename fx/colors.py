"""Popups for editing colours: a palette picker and a per-role style editor.

Both call repaint() before drawing so the screen behind them shows the
latest colours, and the style editor reports every change through
on_change(spec) so the rest of the UI updates live."""

from .themes import StyleSpec, color_label

EDIT_ATTRS = ["bold", "dim", "underline", "reverse", "italic"]


def pick_color(ui, repaint, title, current):
    """Choose a colour from the terminal's palette.

    Returns a colour number, -1 for the terminal default, or None if cancelled."""
    painter = ui.painter
    n = painter.colors
    if n == 0:
        return None
    cols = 16 if n >= 16 else 8
    idx = current if 0 <= current < n else 0
    while True:
        with ui.offscreen():  # sent together with the popup: no flashing
            repaint()
        rows = (n + cols - 1) // cols
        sh, sw = ui.size()
        # the colour-pair pool holds ~240 swatches, so show at most 15 rows at once
        visible = max(1, min(rows, sh - 8, max(1, painter.pool_capacity // cols)))
        first_row = max(0, min(idx // cols - visible // 2, rows - visible))
        footer = "arrows move  Enter pick  d default  n number  Esc cancel"
        y, x, h, w = ui.centered_box(visible + 6, max(cols * 3 + 6, len(footer) + 6), title, footer)
        x0 = x + (w - cols * 3) // 2
        shown = range(first_row * cols, min(n, (first_row + visible) * cols))
        painter.prepare((painter.swatch_fg(i), i) for i in shown)
        for r in range(visible):
            row = first_row + r
            for c in range(cols):
                i = row * cols + c
                if i >= n:
                    break
                attr = painter.swatch(i)
                cell = "[ ]" if i == idx else "   "
                if attr is None:
                    attr, cell = ui.style("text"), f"{i:>3}"[-3:]
                ui.put(y + 2 + r, x0 + c * 3, cell, attr)
        label = color_label(idx)
        name = label if label == str(idx) else f"{idx} ({label})"
        ui.put(y + 3 + visible, x + 3, f"Colour {name}".ljust(w - 6), ui.style("text"))
        sample = painter.swatch(idx)
        if sample is not None:
            ui.put(y + 3 + visible, x + w - 12, " sample ", sample)
        ui.scr.refresh()

        _, key = ui.read_key()
        if key in ("enter", "space"):
            return idx
        if key in ("esc", "q"):
            return None
        if key == "d":
            return -1
        if key == "n":
            text = ui.prompt(f"Colour number (0-{n - 1}): ")
            if text and text.strip().isdigit() and int(text) < n:
                return int(text)
            continue
        moves = {"left": -1, "h": -1, "right": 1, "l": 1, "up": -cols, "k": -cols,
                 "down": cols, "j": cols, "pgup": -cols * visible, "pgdn": cols * visible,
                 "home": -n, "end": n}
        if key in moves:
            idx = max(0, min(n - 1, idx + moves[key]))


def edit_style(ui, repaint, role, label, spec_text, on_change):
    """Edit one role's style: foreground, background and attributes.

    Returns the new style string, or None if cancelled (the caller restores)."""
    spec = StyleSpec.parse(spec_text)
    original = str(spec)
    fields = ["fg", "bg"] + EDIT_ATTRS + ["done"]
    index = 0
    n = ui.painter.colors

    def changed():
        on_change(str(spec))

    while True:
        with ui.offscreen():  # sent together with the popup: no flashing
            repaint()
        y, x, h, w = ui.centered_box(len(fields) + 8, 54, f"Colour: {label}",
                                     "Enter done  Esc cancel")
        top = y + 2
        for i, field in enumerate(fields):
            selected = i == index
            if field in ("fg", "bg"):
                value = spec.fg if field == "fg" else spec.bg
                name = "Foreground" if field == "fg" else "Background"
                text = f"{name:<12} ◂ {color_label(value):<16} ▸"
                attr = ui.painter.cursor(ui.style("text")) if selected else ui.style("text")
                ui.put(top + i, x + 3, text, attr)
                sw = ui.painter.swatch(value) if value >= 0 else None
                ui.put(top + i, x + 3 + len(text) + 2, "    " if sw is not None else "term", sw or ui.style("dim"))
            elif field == "done":
                text = "  Done  "
                attr = ui.painter.cursor(ui.style("text")) if selected else ui.style("text")
                ui.put(top + i + 1, x + 3, text, attr)
            else:
                text = f"[{'x' if field in spec.attrs else ' '}] {field.capitalize()}"
                attr = ui.painter.cursor(ui.style("text")) if selected else ui.style("text")
                ui.put(top + i, x + 3, text.ljust(16), attr)
        sample_y = top + len(fields) + 2
        ui.put(sample_y, x + 3, "Preview: ", ui.style("dim"))
        ui.put(sample_y, x + 12, f"  {label} sample  ", ui.style(role))
        ui.put(sample_y + 1, x + 3, f"Style:   {spec}"[:w - 6], ui.style("dim"))
        hint = "←→ change  Enter palette  d default" if fields[index] in ("fg", "bg") else "Space/Enter toggle"
        ui.put(y + h - 2, x + 3, hint, ui.style("dim"))
        ui.scr.refresh()

        _, key = ui.read_key()
        field = fields[index]
        if key in ("esc", "q"):
            on_change(original)
            return None
        if key in ("down", "j", "tab"):
            index = (index + 1) % len(fields)
        elif key in ("up", "k", "shift-tab"):
            index = (index - 1) % len(fields)
        elif field == "done" and key in ("enter", "space"):
            return str(spec)
        elif field in ("fg", "bg"):
            value = spec.fg if field == "fg" else spec.bg
            if key in ("left", "h", "right", "l") and n:
                step = -1 if key in ("left", "h") else 1
                value = (value + 1 + step) % (n + 1) - 1  # cycles default, 0..n-1
            elif key == "enter":
                picked = pick_color(ui, repaint, "Foreground" if field == "fg" else "Background", value)
                if picked is not None:
                    value = picked
            elif key == "d":
                value = -1
            else:
                continue
            if field == "fg":
                spec.fg = value
            else:
                spec.bg = value
            changed()
        elif key in ("enter", "space"):
            spec.attrs ^= {field}
            changed()

