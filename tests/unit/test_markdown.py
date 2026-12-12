import unittest

from fx import markdown as M
from fx import highlight
from fx.textview import slice_rich, wrap_rich


def text_of(line):
    return "".join(t for t, _ in line)


def render(md, width=60):
    return [text_of(l) for l in M.render(md, width)]


class InlineTests(unittest.TestCase):
    def roles(self, md):
        return [(t.strip(), r) for t, r in M.inline(md) if t.strip()]

    def test_emphasis(self):
        r = dict(self.roles("**bold** *it* ***both*** ~~gone~~ `code` snake_case_name"))
        self.assertEqual(r["bold"], "text+bold")
        self.assertEqual(r["it"], "text+italic")
        self.assertEqual(r["both"], "text+bold+italic")
        self.assertEqual(r["gone"], "text+dim")
        self.assertEqual(r["code"], "syn_string")
        self.assertEqual(r["snake_case_name"], "text")  # intraword underscores aren't emphasis

    def test_links_images_escapes(self):
        segs = M.inline("see [docs](https://x.io/d) or <https://a.b> ![logo](l.png) \\*not\\*")
        text = "".join(t for t, _ in segs)
        self.assertIn("docs (https://x.io/d)", text)
        self.assertIn("https://a.b", text)
        self.assertIn("[img] logo", text)
        self.assertIn("*not*", text)
        self.assertIn(("docs", "syn_func+underline"), segs)

    def test_unclosed_markers_stay_literal(self):
        self.assertEqual("".join(t for t, _ in M.inline("2 * 3 = 6 and a_b")), "2 * 3 = 6 and a_b")


class BlockTests(unittest.TestCase):
    def test_headings(self):
        lines = render("# Title\n\nSub\n---\n\n### Small")
        self.assertEqual(lines[:2], ["TITLE", "━━━━━"])
        self.assertIn("Sub", lines)
        self.assertIn("─" * 3, lines)
        self.assertIn("Small", lines)

    def test_wrapping_and_hard_breaks(self):
        lines = render("word " * 30 + "\n\nfirst  \nsecond", width=40)
        self.assertTrue(all(len(l) <= 40 for l in lines))
        self.assertIn("first", lines)
        self.assertIn("second", lines)

    def test_lists(self):
        M.use_nerd_font(False)
        lines = render("- a\n- b that wraps " + "x " * 30 + "\n  - nested\n- [ ] todo\n- [x] done\n\n1. one\n2. two",
                       width=40)
        self.assertEqual(lines[0], " • a")
        self.assertTrue(lines[2].startswith("   "))           # hanging indent
        self.assertIn("    ◦ nested", lines)
        self.assertIn(" [ ] todo", lines)
        self.assertIn(" [x] done", lines)
        M.use_nerd_font(True)
        try:
            self.assertIn(f" {M.NERD_GLYPHS['todo']} todo", render("- [ ] todo"))
        finally:
            M.use_nerd_font(False)
        self.assertIn(" 1. one", lines)
        self.assertNotIn("", lines[:lines.index(" [x] done")])  # a tight list has no gaps

    def test_code_quote_table_rule(self):
        md = ("```python\nx = 1  # c\n```\n\n> quoted *text*\n\n| a | b |\n|:--|--:|\n| 1 | 22 |\n\n---\n"
              "<!-- secret -->\nafter")
        lines = render(md)
        self.assertIn("▎ python", lines)
        self.assertIn("▎ x = 1  # c", lines)
        self.assertIn("│ quoted text", lines)
        self.assertIn("│ a │  b │", lines)
        self.assertIn("│ 1 │ 22 │", lines)
        self.assertIn("─" * 60, lines)
        self.assertNotIn("secret", "\n".join(lines))
        self.assertIn("after", lines)

    def test_code_is_highlighted(self):
        try:
            import pygments  # noqa: F401
        except ImportError:
            self.skipTest("Pygments not installed")
        code = M.render("```python\ndef f(): pass\n```", 60)
        roles = {r for line in code for _, r in line}
        self.assertIn("syn_keyword", roles)

    def test_wide_table_fits(self):
        md = "| " + " | ".join(f"column{i}" for i in range(12)) + " |\n|" + "---|" * 12 + "\n| " + \
             " | ".join("value" for _ in range(12)) + " |"
        self.assertTrue(all(len(l) <= 60 for l in render(md, 60)))

    def test_front_matter(self):
        lines = render("---\ntitle: x\n---\n# Doc")
        self.assertEqual(lines[0], "title: x")
        self.assertIn("DOC", lines)


class FormatTests(unittest.TestCase):
    def test_rendered_and_raw(self):
        md = "# Hi\n**b**"
        self.assertEqual(text_of(highlight.render(md, "a.md", 10, 40, True)[0]), "HI")
        self.assertEqual(text_of(highlight.render(md, "a.md", 10, 40, False)[0]), "# Hi")
        self.assertEqual(text_of(highlight.render('{"a":1}', "a.json", 10, 40, True)[1]), '  "a": 1')
        self.assertEqual(text_of(highlight.render('{"a":1}', "a.json", 10, 40, False)[0]), '{"a":1}')
        self.assertEqual(highlight.rendered_kind("x.CSV"), "CSV")
        self.assertIsNone(highlight.rendered_kind("x.py"))

    def test_csv_and_tsv(self):
        table = [text_of(l) for l in highlight.render("name,qty\napple,3\npear,12\n", "f.csv", 50, 40)]
        self.assertEqual(table[1], "│ name  │ qty │")
        self.assertIn("│ pear  │ 12  │", table)
        tsv = [text_of(l) for l in highlight.render("a\tb\n1\t2\n", "f.tsv", 50, 40)]
        self.assertIn("│ 1 │ 2 │", tsv)


class ViewerHelperTests(unittest.TestCase):
    def test_wrap_and_slice(self):
        line = [("abcdef", "text"), ("ghij", "syn_string")]
        self.assertEqual([text_of(r) for r in wrap_rich(line, 4)], ["abcd", "efgh", "ij"])
        self.assertEqual(slice_rich(line, 4, 4), [("ef", "text"), ("gh", "syn_string")])


if __name__ == "__main__":
    unittest.main()
