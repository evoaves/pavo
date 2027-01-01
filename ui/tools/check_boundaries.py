#!/usr/bin/env python3
"""Kiểm tra ranh giới kiến trúc của Pavo.

Bản của workspace `ui/` (workspace `engine/` có bản riêng, cùng cách chạy); ranh giới giữa hai phần do `deny.toml` và bảng
dưới đây giữ. Bốn kiểm tra:
  1. Phụ thuộc giữa các crate `pavo-*` đúng bảng cho phép, và `pavo-engine` chỉ đến từ nguồn được duyệt: path tới
     `engine/crates/pavo-engine` của chính repo này, hoặc registry (sau khi phát hành). Git bị từ chối.
  2. API riêng của OS chỉ được dùng trong module `platform` của `pavo-engine`; mọi crate khác không dùng trực tiếp.

  3. Không có vòng phụ thuộc giữa các module cấp cao của `crates/pavo-ui/src` (`check_module_cycles`).
  4. Mọi cạnh giữa các module đó đi xuống tầng thấp hơn hẳn theo `MODULE_LAYERS`, và mọi module có tầng
     (`check_module_layers`).

Kiểm tra 3 và 4 không có danh sách ngoại lệ: vi phạm thì sửa mã, hoặc xếp tầng cho module mới trong `MODULE_LAYERS`.
Phần đồ thị (`module_edges`, `_sccs`, `check_module_cycles`) chép từ pavo-engine
tools/check_boundaries.py, bỏ mọi nhánh ngoại lệ vòng; đồng bộ thủ công: thay đổi
ở một bên phải đưa sang bên kia. Cạnh lấy từ `tools/rust_scan.py` ở chế độ bảo thủ, không tính mã test; giới hạn của bộ
quét ghi ở đầu tệp đó (đáng chú ý: phụ thuộc chỉ qua lời gọi phương thức `x.f()` không có đường dẫn nên không thấy).

Dùng:  python tools/check_boundaries.py [--root .]
Thoát 0 nếu sạch, 1 nếu có vi phạm, 2 nếu không chạy được `cargo metadata` hoặc workspace không có crate `pavo-ui`.
"""
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rust_scan as rs  # noqa: E402  (bộ quét văn bản Rust và đồ thị module dùng chung với generate_codemap.py)

# Crate Pavo -> các crate Pavo nó được phép phụ thuộc.
ALLOWED_CRATE_DEPS = {
    "pavo-engine": set(),
    "pavo-ui": {"pavo-engine"},
    "pavo-inspector": {"pavo-engine"},
}

ENGINE = "pavo-engine"
UI = "pavo-ui"
ENGINE_DIR = "engine/crates/pavo-engine"
ENGINE_REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
# Chỉ trong crate pavo-engine, module này được dùng API OS.
PLATFORM_MODULE = "platform"
# `winit::platform::` là phần mở rộng theo nền tảng của winit; `raw_window_handle::` (kể cả `winit::raw_window_handle::`)
# là handle thô của cửa sổ/display. Kiểu `winit::window::Window` thuần không bị coi là API OS.
OS_PATHS = ("windows", "windows_sys", "winapi", "objc2", "ndk", "jni", "web_sys", "raw_window_handle", "winit::platform")

_OS_USE = re.compile(r"\b(" + "|".join(OS_PATHS) + r")::")
_LINE_COMMENT = re.compile(r"//.*")


def _engine_source_error(dep, engine_in_workspace):
    """Trả về thông báo lỗi nếu nguồn của dependency `pavo-engine` không được duyệt, ngược lại None."""
    source = dep.get("source")
    if source is None:  # path dependency
        path = (dep.get("path") or "").replace("\\", "/")
        if engine_in_workspace or f"/{path}".endswith(f"/{ENGINE_DIR}"):
            return None
        return f"`pavo-engine` phải là path tới `{ENGINE_DIR}` của repo này (đang là `{path}`)"
    if source == ENGINE_REGISTRY:
        return None
    return f"`pavo-engine` đến từ nguồn không được duyệt `{source}` (chỉ path `{ENGINE_DIR}` hoặc crates.io)"


def check_crate_dag(metadata):
    """metadata: kết quả `cargo metadata --no-deps`."""
    errors = []
    members = {p["name"] for p in metadata["packages"]}
    for pkg in metadata["packages"]:
        name = pkg["name"]
        if not name.startswith("pavo-"):
            continue
        if name not in ALLOWED_CRATE_DEPS:
            errors.append(f"crate `{name}` chưa có trong bảng cho phép (tools/check_boundaries.py)")
            continue
        for dep in pkg["dependencies"]:
            dname = dep["name"]
            if not dname.startswith("pavo-"):
                continue
            if dname not in ALLOWED_CRATE_DEPS:
                errors.append(f"`{name}` phụ thuộc crate Pavo không có trong bảng cho phép: `{dname}`")
            elif dname not in ALLOWED_CRATE_DEPS[name]:
                errors.append(f"`{name}` không được phụ thuộc `{dname}`")
            elif dname == ENGINE:
                err = _engine_source_error(dep, ENGINE in members)
                if err:
                    errors.append(f"`{name}`: {err}")
    return errors


def check_os_api(src, allow_platform=False):
    """Quét mọi *.rs dưới `src`. Nếu `allow_platform`, module `platform` được dùng API OS."""
    src = Path(src)
    if not src.is_dir():
        return [f"không thấy thư mục {src}"]
    errors = []
    for path in sorted(src.rglob("*.rs")):
        first = path.relative_to(src).parts[0]
        module = first[:-3] if first.endswith(".rs") else first
        if allow_platform and module == PLATFORM_MODULE:
            continue
        text = "\n".join(_LINE_COMMENT.sub("", line) for line in path.read_text(encoding="utf-8").splitlines())
        for m in _OS_USE.finditer(text):
            line = text.count("\n", 0, m.start()) + 1
            where = "ngoài module `platform`" if allow_platform else f"trong crate không phải `{ENGINE}`"
            errors.append(f"{path.as_posix()}:{line}: API OS `{m.group(1)}::` chỉ được dùng trong `{ENGINE}::{PLATFORM_MODULE}`, đang dùng {where}")
    return errors


def check_workspace_os_api(metadata):
    errors = []
    for pkg in metadata["packages"]:
        if pkg["name"].startswith("pavo-"):
            src = Path(pkg["manifest_path"]).parent / "src"
            errors += check_os_api(src, allow_platform=pkg["name"] == ENGINE)
    return errors


# Tầng của module cấp cao trong `crates/pavo-ui/src`, thấp trước (tầng = chỉ số). Module chỉ được phụ thuộc module ở
# tầng THẤP HƠN HẲN; cùng tầng không được phụ thuộc nhau. Nguồn duy nhất của bảng tầng (tài liệu chỉ trỏ tới đây).
MODULE_LAYERS = (
    ("engine",),
    ("callback", "host", "id", "layout_types", "shortcuts", "text_edit"),
    ("capture", "dock_model", "keyboard", "notifications", "retained", "styles", "tray"),
    ("themes",),
    ("icons",),
    ("components",),
    ("widget_state",),
    ("invalidation",),
    ("runtime",),
    ("layouts",),
    ("painter",),
    ("widgets",),
    ("dispatch", "paint"),
    ("accessibility",),
    ("app",),
    ("testing",),
)


def module_edges(src):
    """Cạnh `a -> b` giữa các module cấp cao (khác nhau) của cây `src`, theo `rust_scan.module_edges` ở chế độ bảo
    thủ (không tính mã test; không bao giờ ít cạnh hơn bộ quét theo đường dẫn + `crate::x` cũ). Trả
    {(a, b): [(tệp, dòng)]}."""
    return rs.module_edges(rs.Crate(src), conservative=True)


def _sccs(nodes, adj):
    """Tarjan: các thành phần liên thông mạnh có hơn một nút."""
    index, low, on, stack, out, counter = {}, {}, set(), [], [], [0]

    def visit(v):
        index[v] = low[v] = counter[0]
        counter[0] += 1
        stack.append(v)
        on.add(v)
        for w in sorted(adj.get(v, ())):
            if w not in index:
                visit(w)
                low[v] = min(low[v], low[w])
            elif w in on:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            comp = []
            while True:
                w = stack.pop()
                on.discard(w)
                comp.append(w)
                if w == v:
                    break
            if len(comp) > 1:
                out.append(tuple(sorted(comp)))

    for v in sorted(nodes):
        if v not in index:
            visit(v)
    return sorted(out)


def check_module_cycles(src):
    """Không có vòng phụ thuộc giữa module cấp cao. Không có ngoại lệ."""
    src = Path(src)
    if not src.is_dir():
        return [f"không thấy thư mục {src}"]
    errors = []
    edges = module_edges(src)
    adj = {}
    for a, b in edges:
        adj.setdefault(a, set()).add(b)
    nodes = set(adj) | {b for a, b in edges}
    for comp in _sccs(nodes, adj):
        inside = sorted((a, b) for (a, b) in edges if a in comp and b in comp)
        detail = "; ".join(f"{a}->{b} ({edges[(a, b)][0][0]}:{edges[(a, b)][0][1]})" for a, b in inside)
        errors.append(f"vòng phụ thuộc giữa module {', '.join(comp)}: {detail}")
    return errors


def check_module_layers(src, layers=None):
    """Mọi cạnh giữa module cấp cao đi xuống tầng thấp hơn hẳn theo `layers` (mặc định `MODULE_LAYERS`); mỗi chỗ nhắc
    vi phạm là một lỗi `tệp:dòng`. Cũng là lỗi: module của cây chưa có tầng; mục của bảng không còn trong cây; đích không
    phải module. Tên mà `lib.rs` re-export từ một module đã là cạnh tới module đó
    nên không báo lần hai. Module test-only không tính, kể cả khi có tên trong bảng."""
    src = Path(src)
    if not src.is_dir():
        return [f"không thấy thư mục {src}"]
    layers = MODULE_LAYERS if layers is None else layers
    tier = {name: i for i, names in enumerate(layers) for name in names}
    crate = rs.Crate(src)
    edges = module_edges(src)
    # Nguồn của cạnh có thể là thư mục không có tệp gốc khai báo (chế độ bảo thủ): cũng phải có tầng.
    tree = {name for name, m in crate.modules.items() if not m.test_only} | {a for a, b in edges}
    errors = [f"module `{m}` chưa có tầng trong MODULE_LAYERS" for m in sorted(tree - set(tier))]
    errors += [f"mục `{m}` của MODULE_LAYERS không còn trong cây {src.as_posix()}" for m in sorted(set(tier) - tree)]
    for (a, b), places in sorted(edges.items()):
        if b not in tree:
            if b in crate.lib_reexports:
                continue
            why = f"module `{a}` nhắc `crate::{b}`: không phải module khai báo ở lib.rs"
        elif a not in tier or b not in tier or tier[b] < tier[a]:
            continue
        else:
            why = f"module `{a}` (tầng {tier[a]}) import `crate::{b}` (tầng {tier[b]}): chỉ được phụ thuộc tầng thấp hơn"
        errors += [f"{path}:{line}: {why}" for path, line in places]
    return errors


def check_workspace_modules(metadata):
    errors = []
    for pkg in metadata["packages"]:
        if pkg["name"] == UI:
            src = Path(pkg["manifest_path"]).parent / "src"
            errors += check_module_cycles(src) + check_module_layers(src)
    return errors


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    args = ap.parse_args(argv)
    # Console Windows mặc định cp1252 không in được tiếng Việt.
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=Path(args.root), capture_output=True, text=True, check=False,
    )
    if out.returncode != 0:
        print("cargo metadata thất bại:\n" + out.stderr, file=sys.stderr)
        return 2
    metadata = json.loads(out.stdout)
    if not any(p["name"] == UI for p in metadata["packages"]):
        print(f"Không thấy crate `{UI}` trong workspace tại {args.root}: sai --root?", file=sys.stderr)
        return 2
    errors = check_crate_dag(metadata) + check_workspace_os_api(metadata) + check_workspace_modules(metadata)
    if errors:
        print("Vi phạm ranh giới kiến trúc:")
        for e in errors:
            print("  - " + e)
        return 1
    print("Ranh giới kiến trúc: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
