#!/usr/bin/env python3
"""Sinh bảng Unicode của phần chữ (`crates/pavo-engine/src/unicode/tables.rs`) và tệp test đi kèm (`tests/unicode/`).

Nguồn là tệp của Unicode, mỗi thuật toán một phiên bản (`BIDI`, `LINES`, `TEXT`): đúng phiên bản mà engine dùng trước khi tự viết phần
này (ADR 0034). Nâng phiên bản là đổi hành vi, nên phải làm riêng và so lại.

Dùng:
  python tools/generate_unicode_tables.py --data DIR --fetch   tải tệp còn thiếu từ unicode.org vào DIR rồi sinh
  python tools/generate_unicode_tables.py --data DIR           sinh từ DIR, không dùng mạng
  python tools/generate_unicode_tables.py --data DIR --check   không ghi; thoát 1 nếu tệp trong kho khác tệp sinh ra
"""
import argparse
import gzip
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

BIDI = "16.0.0"
LINES = "15.0.0"
TEXT = "18.0.0"
COUNT = 0x110000

SOURCES = [
    (BIDI, "extracted/DerivedBidiClass.txt"),
    (BIDI, "BidiBrackets.txt"),
    (BIDI, "UnicodeData.txt"),
    (BIDI, "BidiTest.txt"),
    (BIDI, "BidiCharacterTest.txt"),
    (LINES, "LineBreak.txt"),
    (LINES, "EastAsianWidth.txt"),
    (LINES, "UnicodeData.txt"),
    (LINES, "emoji/emoji-data.txt"),
    (LINES, "auxiliary/LineBreakTest.txt"),
    (TEXT, "Scripts.txt"),
    (TEXT, "DerivedCoreProperties.txt"),
    (TEXT, "emoji/emoji-data.txt"),
    (TEXT, "auxiliary/GraphemeBreakProperty.txt"),
    (TEXT, "auxiliary/GraphemeBreakTest.txt"),
    (TEXT, "auxiliary/WordBreakProperty.txt"),
    (TEXT, "auxiliary/WordBreakTest.txt"),
]
# Tệp test được chép vào kho, không có ghi chú cuối dòng.
TESTS = [
    (BIDI, "BidiTest.txt"),
    (BIDI, "BidiCharacterTest.txt"),
    (LINES, "auxiliary/LineBreakTest.txt"),
    (TEXT, "auxiliary/GraphemeBreakTest.txt"),
    (TEXT, "auxiliary/WordBreakTest.txt"),
]

BIDI_CLASSES = (
    "L R AL EN ES ET AN CS NSM BN B S WS ON LRE LRO RLE RLO PDF LRI RLI FSI PDI"
).split()
# Lớp ngắt dòng sau luật LB1, cộng hai lớp mà luật LB30 và LB30b cần: ngoặc mở rộng kiểu Đông Á, và emoji chưa có ký tự.
LINE_CLASSES = (
    "BK CR LF CM NL WJ ZW GL SP ZWJ B2 BA BB HY CB CL CP EX IN NS OP QU IS NU PO PR SY AL EB EM H2 H3 HL ID JL JV JT RI"
    " WIDE_OP PICT"
).split()
GRAPHEME_CLASSES = (
    "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT Extended_Pictographic"
).split()
CONJUNCTS = ["None", "Linker", "Consonant", "Extend"]
WORD_CLASSES = (
    "Other CR LF Newline Extend ZWJ Format Regional_Indicator Katakana Hebrew_Letter ALetter Single_Quote Double_Quote"
    " MidNumLet MidLetter MidNum Numeric ExtendNumLet WSegSpace"
).split()


def rows(text):
    """Các dòng dữ liệu của một tệp Unicode, mỗi dòng là danh sách trường."""
    for line in text.splitlines():
        line = line.split("#")[0].strip()
        if line:
            yield [field.strip() for field in line.split(";")]


def span(field):
    first, _, last = field.partition("..")
    return range(int(first, 16), int(last or first, 16) + 1)


def property_of(text, default, key=None):
    """Giá trị của mọi mã ký tự. `key` chọn một thuộc tính trong tệp có nhiều thuộc tính."""
    values = [default] * COUNT
    for fields in rows(text):
        if key is not None:
            if fields[1] != key:
                continue
            value = fields[2] if len(fields) > 2 else True
        else:
            value = fields[1]
        for code in span(fields[0]):
            values[code] = value
    return values


def with_missing(text, values, names):
    """Áp các dòng `@missing` cho mã chưa có trong tệp (`None`). Dòng sau thắng dòng trước."""
    defaults = [None] * COUNT
    for line in text.splitlines():
        if line.startswith("# @missing:"):
            codes, _, value = line[len("# @missing:"):].partition(";")
            value = names[value.strip()]
            for code in span(codes.strip()):
                defaults[code] = value
    return [default if value is None else value for value, default in zip(values, defaults)]


def categories(text):
    """General_Category của mọi mã có trong `UnicodeData.txt`; `Cn` cho phần còn lại."""
    found = ["Cn"] * COUNT
    first = None
    for line in text.splitlines():
        fields = line.split(";")
        code = int(fields[0], 16)
        if fields[1].endswith(", First>"):
            first = code
            continue
        for at in range(code if first is None else first, code + 1):
            found[at] = fields[2]
        first = None
    return found


def line_classes(text, widths, category, pictographs):
    """Lớp ngắt dòng sau LB1.

    Mọi ký tự lớp SA (Thái, Lào, Khmer, Miến) thành AL, kể cả dấu, mà LB1 cho thành CM: như thư viện cũ. Khác nhau chỉ khi dấu đứng sau
    một ký tự không thuộc hệ chữ của nó, như chữ Hán: thành CM thì cả hai là một cụm mà không font nào có.
    """
    classes = property_of(text, "XX")
    for code, name in enumerate(classes):
        if pictographs[code] and category[code] == "Cn":
            if name != "ID":
                raise ValueError(f"U+{code:04X}: emoji chưa có ký tự có lớp {name}, không phải ID")
            classes[code] = "PICT"
        elif name in ("AI", "SG", "XX", "SA"):
            classes[code] = "AL"
        elif name == "CJ":
            classes[code] = "NS"
        elif name in ("OP", "CP") and widths[code] in ("F", "W", "H"):
            if name == "CP":
                raise ValueError(f"U+{code:04X}: ngoặc đóng rộng lớp CP; LB30 cần thêm một lớp")
            classes[code] = "WIDE_OP"
    return [LINE_CLASSES.index(name) for name in classes]


def grapheme_classes(text, pictographs, conjuncts):
    """Bốn bit thấp: lớp grapheme; hai bit trên: Indic_Conjunct_Break."""
    classes = property_of(text, "Other")
    found = []
    for code, name in enumerate(classes):
        if pictographs[code]:
            if name != "Other":
                raise ValueError(f"U+{code:04X}: emoji có lớp {name}")
            name = "Extended_Pictographic"
        found.append(GRAPHEME_CLASSES.index(name) | CONJUNCTS.index(conjuncts[code]) << 4)
    return found


def word_classes(text, pictographs):
    """Năm bit thấp: lớp từ; bit 5: Extended_Pictographic."""
    classes = property_of(text, "Other")
    return [WORD_CLASSES.index(name) | (32 if pictographs[code] else 0) for code, name in enumerate(classes)]


def scripts(text):
    values = property_of(text, "Unknown")
    names = ["Common", "Inherited", "Unknown"]
    names += sorted(set(values) - set(names))
    index = {name: at for at, name in enumerate(names)}
    return names, [index[value] for value in values]


def brackets(text, data):
    """`(ngoặc, ngoặc mở của cặp, có mở không)`; ngoặc mở đã đổi về dạng chuẩn tắc tương đương."""
    canonical = {}
    for line in data.splitlines():
        fields = line.split(";")
        if fields[5] and not fields[5].startswith("<") and " " not in fields[5]:
            canonical[int(fields[0], 16)] = int(fields[5], 16)
    found = []
    for code, other, kind in rows(text):
        code, other = int(code, 16), int(other, 16)
        opening = code if kind == "o" else other
        found.append((code, canonical.get(opening, opening), kind == "o"))
    return sorted(found)


def decompositions(data):
    """`(ký tự, phần đầu, phần sau)` của mọi cách tách chuẩn tắc một bước, xếp theo mã; `phần sau` là 0 khi chỉ có một phần.

    Chữ Hàn ghép sẵn không có trong tệp: chúng được tách bằng phép tính.
    """
    found = []
    for line in data.splitlines():
        fields = line.split(";")
        if fields[5] and not fields[5].startswith("<"):
            parts = [int(part, 16) for part in fields[5].split()]
            if len(parts) > 2:
                raise ValueError(f"U+{fields[0]}: tách thành hơn hai phần")
            found.append((int(fields[0], 16), parts[0], parts[1] if len(parts) == 2 else 0))
    return sorted(found)


def ranges(values):
    """Các khoảng `(đầu, cuối)` liền nhau mà giá trị là đúng."""
    found = []
    for code, value in enumerate(values):
        if not value:
            continue
        if found and found[-1][1] == code - 1:
            found[-1] = (found[-1][0], code)
        else:
            found.append((code, code))
    return found


def blocks(values, size):
    """Chia `values` thành khối `size`, mỗi khối khác nhau giữ một lần: `(chỉ số khối, nội dung)`."""
    seen, index, content = {}, [], []
    for at in range(0, len(values), size):
        block = tuple(values[at:at + size])
        if block not in seen:
            seen[block] = len(seen)
            content.extend(block)
        index.append(seen[block])
    return index, content


def trie(values):
    """Bảng ba tầng: 512 ký tự, 8 ký tự, từng ký tự."""
    rest = values[-1]
    end = COUNT
    while end and values[end - 1] == rest:
        end -= 1
    end = (end + 511) // 512 * 512
    middle, leaves = blocks(values[:end], 8)
    top, middle = blocks(middle, 64)
    if max(top, default=0) > 255 or max(middle, default=0) > 65535:
        raise ValueError("bảng quá lớn cho kiểu của tầng")
    return top, middle, leaves, rest


def look_up(table, code):
    top, middle, leaves, rest = table
    if code >> 9 >= len(top):
        return rest
    return leaves[middle[top[code >> 9] * 64 + (code >> 3 & 63)] * 8 + (code & 7)]


def numbers(values):
    lines, line = [], "       "
    for value in values:
        item = f" {value},"
        if len(line) + len(item) > 140:
            lines.append(line)
            line = "       "
        line += item
    return "\n".join(lines + [line])


def table_rs(name, doc, values):
    top, middle, leaves, rest = trie(values)
    return f"""/// {doc}
#[rustfmt::skip]
pub(super) static {name}: Table = Table {{
    top: &[
{numbers(top)}
    ],
    middle: &[
{numbers(middle)}
    ],
    leaves: &[
{numbers(leaves)}
    ],
    rest: {rest},
}};
"""


def module_rs(name, doc, names, shift=0):
    items = [(at << shift, item.upper()) for at, item in enumerate(names) if item != "None"]
    lines = [f"    pub(crate) const {item}: u8 = {value};" for value, item in items]
    return f"/// {doc}\npub(super) mod {name} {{\n" + "\n".join(lines) + "\n}\n"


def tables_rs(read):
    names, script = scripts(read(TEXT, "Scripts.txt"))
    text = read(BIDI, "extracted/DerivedBidiClass.txt")
    long_names = {
        "Left_To_Right": "L", "Right_To_Left": "R", "Arabic_Letter": "AL", "European_Terminator": "ET",
        "Boundary_Neutral": "BN",
    }
    bidi = with_missing(text, property_of(text, None), long_names)
    lines = line_classes(
        read(LINES, "LineBreak.txt"),
        property_of(read(LINES, "EastAsianWidth.txt"), "N"),
        categories(read(LINES, "UnicodeData.txt")),
        property_of(read(LINES, "emoji/emoji-data.txt"), False, "Extended_Pictographic"),
    )
    pictographs = property_of(read(TEXT, "emoji/emoji-data.txt"), False, "Extended_Pictographic")
    conjuncts = property_of(read(TEXT, "DerivedCoreProperties.txt"), "None", "InCB")
    pairs = brackets(read(BIDI, "BidiBrackets.txt"), read(BIDI, "UnicodeData.txt"))
    pairs_rs = "\n".join(
        f"    ('\\u{{{code:x}}}', '\\u{{{opening:x}}}', {str(opens).lower()})," for code, opening, opens in pairs
    )
    parts_of = decompositions(read(BIDI, "UnicodeData.txt"))
    parts_rs = "\n".join(f"    ('\\u{{{code:x}}}', '\\u{{{first:x}}}', '\\u{{{second:x}}}')," for code, first, second in parts_of)
    emoji = ranges(property_of(read(TEXT, "emoji/emoji-data.txt"), False, "Emoji_Presentation"))
    emoji_rs = "\n".join(f"    ('\\u{{{first:x}}}', '\\u{{{last:x}}}')," for first, last in emoji)
    scripts_rs = "\n".join(f"    pub(crate) const {name}: Self = Self({at});" for at, name in enumerate(names))
    names_rs = "\n".join(f'    "{name}",' for name in names)
    parts = [
        f"""//! Sinh bằng `tools/generate_unicode_tables.py`; không sửa tay.
//!
//! Dữ liệu của Unicode: {BIDI} cho chữ hai chiều và cách tách ký tự, {LINES} cho ngắt dòng, {TEXT} cho hệ chữ, grapheme và từ. Giấy phép: `THIRD_PARTY_NOTICES.md`.

use super::{{Script, Table}};
""",
        module_rs("bidi", "Lớp BiDi (UAX #9).", BIDI_CLASSES),
        module_rs("line", "Lớp ngắt dòng (UAX #14) sau luật LB1.", LINE_CLASSES),
        module_rs("grapheme", "Lớp grapheme (UAX #29).", GRAPHEME_CLASSES),
        module_rs("conjunct", "Indic_Conjunct_Break, ở hai bit trên lớp grapheme.", CONJUNCTS, 4),
        module_rs("word", "Lớp từ (UAX #29).", WORD_CLASSES),
        f"""/// Tên như trong tệp của Unicode.
#[allow(
    dead_code,
    non_upper_case_globals,
    reason = "đủ mọi hệ chữ, dù engine chỉ nhắc tên một phần"
)]
impl Script {{
{scripts_rs}
}}
""",
        f"""/// Tên của từng hệ chữ, để so với mốc.
#[cfg(test)]
#[rustfmt::skip]
pub(super) static SCRIPT_NAMES: &[&str] = &[
{names_rs}
];
""",
        f"""/// Ngoặc có cặp: `(ngoặc, ngoặc mở của cặp, có mở không)`, xếp theo mã. Hai ngoặc mở tương đương chuẩn tắc được coi là một.
#[rustfmt::skip]
pub(super) static BRACKETS: &[(char, char, bool)] = &[
{pairs_rs}
];
""",
        f"""/// Cách tách chuẩn tắc một bước: `(ký tự, phần đầu, phần sau)`, xếp theo mã; phần sau là U+0000 khi chỉ có một phần. Không có chữ
/// Hàn ghép sẵn.
#[rustfmt::skip]
pub(super) static DECOMPOSITIONS: &[(char, char, char)] = &[
{parts_rs}
];
""",
        f"""/// Ký tự mặc định hiện như emoji (Emoji_Presentation): `(đầu, cuối)` của từng khoảng, xếp theo mã.
#[rustfmt::skip]
pub(super) static EMOJI: &[(char, char)] = &[
{emoji_rs}
];
""",
        table_rs("BIDI", "Lớp BiDi: xem [`bidi`].", [BIDI_CLASSES.index(name) for name in bidi]),
        table_rs("LINE", "Lớp ngắt dòng: xem [`line`].", lines),
        table_rs("SCRIPT", "Số của [`Script`].", script),
        table_rs(
            "GRAPHEME",
            "Bốn bit thấp: [`grapheme`]; hai bit trên: [`conjunct`].",
            grapheme_classes(read(TEXT, "auxiliary/GraphemeBreakProperty.txt"), pictographs, conjuncts),
        ),
        table_rs(
            "WORD",
            "Năm bit thấp: [`word`]; bit 5: Extended_Pictographic.",
            word_classes(read(TEXT, "auxiliary/WordBreakProperty.txt"), pictographs),
        ),
    ]
    return "\n".join(parts)


def test_data(text):
    """Dữ liệu của một tệp test, không có ghi chú và dòng `@Reorder` (thứ tự hiển thị suy từ mức)."""
    lines = (line.split("#")[0].strip() for line in text.splitlines())
    return "".join(line + "\n" for line in lines if line and not line.startswith("@Reorder"))


def fetch(data):
    def one(source):
        version, name = source
        path = data / version / name
        if not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(f"https://www.unicode.org/Public/{version}/ucd/{name}", timeout=120) as answer:
                path.write_bytes(answer.read())

    with ThreadPoolExecutor(6) as pool:
        list(pool.map(one, SOURCES))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args(argv)
    if args.fetch:
        fetch(args.data)
    missing = [f"{version}/{name}" for version, name in SOURCES if not (args.data / version / name).is_file()]
    if missing:
        print("thiếu tệp nguồn (dùng --fetch):", *missing, sep="\n  ")
        return 1

    def read(version, name):
        return (args.data / version / name).read_text(encoding="utf-8")

    crate = args.root / "crates/pavo-engine"
    outputs = {crate / "src/unicode/tables.rs": tables_rs(read)}
    for version, name in TESTS:
        outputs[crate / "tests/unicode" / (Path(name).name + ".gz")] = test_data(read(version, name))
    stale = []
    for path, content in outputs.items():
        packed = path.suffix == ".gz"
        old = None
        if path.is_file():
            old = gzip.decompress(path.read_bytes()) if packed else path.read_bytes().replace(b"\r\n", b"\n")
        new = content.encode("utf-8")
        if old == new:
            continue
        stale.append(path)
        if not args.check:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(gzip.compress(new, 9, mtime=0) if packed else new)
    for path in stale:
        print("lệch:" if args.check else "đã ghi:", path.relative_to(args.root).as_posix())
    return 1 if args.check and stale else 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
