"""Test cho tools/generate_unicode_tables.py (dữ liệu giả; không cần mạng hay cargo)."""
import contextlib
import io
import random
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import generate_unicode_tables as gut  # noqa: E402


class Parsing(unittest.TestCase):
    def test_ranges_comments_and_default(self):
        values = gut.property_of("# đầu tệp\n0041..0043 ; A # chữ\n0045;B\n", "-")
        self.assertEqual(values[0x40:0x46], ["-", "A", "A", "A", "-", "B"])

    def test_one_property_of_many(self):
        text = "0041 ; InCB; Linker\n0042 ; Other\n0043 ; InCB; Extend\n"
        self.assertEqual(gut.property_of(text, "None", "InCB")[0x41:0x44], ["Linker", "None", "Extend"])

    def test_the_last_missing_line_wins(self):
        text = "# @missing: 0000..10FFFF; Left\n# @missing: 0010..0012; Right\n0011 ; X\n"
        values = gut.with_missing(text, gut.property_of(text, None), {"Left": "L", "Right": "R"})
        self.assertEqual(values[0x0F:0x14], ["L", "R", "X", "R", "L"])

    def test_first_and_last_lines_of_a_block(self):
        text = "0041;A;Lu;\n4E00;<H, First>;Lo;\n4E05;<H, Last>;Lo;\n"
        found = gut.categories(text)
        self.assertEqual((found[0x41], found[0x42], found[0x4E03], found[0x4E06]), ("Lu", "Cn", "Lo", "Cn"))

    def test_equivalent_opening_brackets_are_one(self):
        data = "2329;A;Ps;0;ON;3008;\n3008;B;Ps;0;ON;;\n"
        pairs = gut.brackets("2329; 232A; o\n232A; 2329; c\n0028; 0029; o\n", data)
        self.assertEqual(pairs, [(0x28, 0x28, True), (0x2329, 0x3008, True), (0x232A, 0x3008, False)])

    def test_only_canonical_decompositions(self):
        data = "00C1;A;Lu;0;L;0041 0301;\n00A0;B;Zs;0;CS;<noBreak> 0020;\n212B;C;Lu;0;L;00C5;\n0041;D;Lu;0;L;;\n"
        self.assertEqual(gut.decompositions(data), [(0xC1, 0x41, 0x301), (0x212B, 0xC5, 0)])
        with self.assertRaises(ValueError):
            gut.decompositions("0041;A;Lu;0;L;0042 0043 0044;\n")


class LineClasses(unittest.TestCase):
    def classes(self, text, wide=(), unassigned=(), emoji=()):
        width = ["W" if code in wide else "N" for code in range(gut.COUNT)]
        category = ["Cn" if code in unassigned else "Lo" for code in range(gut.COUNT)]
        pictographs = [code in emoji for code in range(gut.COUNT)]
        return [gut.LINE_CLASSES[i] for i in gut.line_classes(text, width, category, pictographs)[:6]]

    def test_first_rule(self):
        found = self.classes("0000;AI\n0001;SA\n0002;CJ\n0003;OP\n0004;OP\n", wide={4})
        self.assertEqual(found, ["AL", "AL", "NS", "OP", "WIDE_OP", "AL"])

    def test_unassigned_emoji(self):
        self.assertEqual(self.classes("0000;ID\n0001;ID\n", unassigned={0}, emoji={0, 1})[:2], ["PICT", "ID"])

    def test_surprises_in_the_data_are_errors(self):
        with self.assertRaises(ValueError):
            self.classes("0000;CP\n", wide={0})
        with self.assertRaises(ValueError):
            self.classes("0000;AL\n", unassigned={0}, emoji={0})


class Tables(unittest.TestCase):
    def test_every_value_is_found_again(self):
        rng = random.Random(3)
        values = [0] * gut.COUNT
        for _ in range(60):
            start = rng.randrange(0xE0000)
            length = rng.randrange(1, 900)
            values[start:start + length] = [rng.randrange(5)] * length
        table = gut.trie(values)
        marks = {0, gut.COUNT - 1, 0xE0000}
        marks.update(at + step for at in range(1, gut.COUNT) if values[at] != values[at - 1] for step in (-1, 0))
        marks.update(rng.randrange(gut.COUNT) for _ in range(5000))
        for code in marks:
            self.assertEqual(gut.look_up(table, code), values[code], hex(code))

    def test_neighbours_are_one_range(self):
        self.assertEqual(gut.ranges([True, True, False, True, False, False, True, True, True]), [(0, 1), (3, 3), (6, 8)])
        self.assertEqual(gut.ranges([False]), [])

    def test_data_of_a_test_file(self):
        text = "# đầu\n@Levels: x 1\n@Reorder: 1\nL R; 7 # ghi chú\n\n"
        self.assertEqual(gut.test_data(text), "@Levels: x 1\nL R; 7\n")


class Cli(unittest.TestCase):
    def test_missing_sources_are_named(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                code = gut.main(["--data", tmp, "--root", tmp])
        self.assertEqual(code, 1)
        self.assertIn("16.0.0/BidiTest.txt", out.getvalue())


if __name__ == "__main__":
    unittest.main()
