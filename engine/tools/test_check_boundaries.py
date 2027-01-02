import contextlib
import io
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check_boundaries as cb

# Giới hạn chờ mỗi lần chạy script thật (giây): quá thì subprocess.TimeoutExpired nêu lệnh và test đỏ, không treo.
CLI_TIMEOUT = 60


# Cấu hình `unsafe` (ADR 0024 QĐ-3) mà mọi workspace giả phải có để script thật thoát 0.
ROOT_LINTS = '[workspace.lints.rust]\nunsafe_code = "deny"\n'
CRATE_LINTS = "[lints]\nworkspace = true\n"
FORBID = '#![cfg_attr(\n    not(any(windows, all(target_os = "linux", feature = "file-dialog"))),\n    forbid(unsafe_code)\n)]\n'


def pkg(name, deps=(), manifest="/x/crates/c/Cargo.toml"):
    return {"name": name, "dependencies": [{"name": d} for d in deps], "manifest_path": manifest}


class CrateDag(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(cb.check_crate_dag({"packages": [pkg("pavo-engine", ["wgpu", "winit"])]}), [])

    def test_engine_must_not_depend_on_ui(self):
        errs = cb.check_crate_dag({"packages": [pkg("pavo-engine", ["pavo-ui"])]})
        self.assertEqual(len(errs), 1)
        self.assertIn("pavo-ui", errs[0])

    def test_engine_must_not_depend_on_inspector(self):
        self.assertEqual(len(cb.check_crate_dag({"packages": [pkg("pavo-engine", ["pavo-inspector"])]})), 1)

    def test_ui_crate_must_not_live_in_engine_repo(self):
        errs = cb.check_crate_dag({"packages": [pkg("pavo-engine"), pkg("pavo-ui", ["pavo-engine"])]})
        self.assertEqual(len(errs), 2)  # crate lạ + phụ thuộc pavo-*

    def test_non_pavo_name_prefix_not_flagged(self):
        self.assertEqual(cb.check_crate_dag({"packages": [pkg("pavo-engine", ["pavoapp", "pavo"])]}), [])


class OsApi(unittest.TestCase):
    def run_check(self, files):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d)
            for rel, content in files.items():
                p = src / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(content, encoding="utf-8")
            return cb.check_os_api(src)

    def test_clean(self):
        self.assertEqual(self.run_check({"lib.rs": "pub mod render;", "render.rs": "use crate::geometry::Rect;"}), [])

    def test_platform_may_use_os(self):
        self.assertEqual(self.run_check({"platform.rs": "use windows::Win32::Foundation::HWND;"}), [])
        self.assertEqual(self.run_check({"platform/win.rs": "use winit::platform::windows::WindowExtWindows;"}), [])
        self.assertEqual(self.run_check({"platform.rs": "use winit::raw_window_handle::HasWindowHandle; use raw_window_handle::X;"}), [])

    def test_other_module_must_not_use_os(self):
        for stmt in (
            "let _ = winapi::um::winuser::GetDC;",
            "use windows_sys::Win32::X;",
            "use objc2::rc::Id;",
            "impl zbus::object_server::Interface for T {}",
            "use zbus::Connection;",
            "use ndk::native_window::NativeWindow;",
            "use jni::JNIEnv;",
            "use web_sys::Window;",
            "use accesskit::Node;",
            "use accesskit_windows::SubclassingAdapter;",
        ):
            errs = self.run_check({"render.rs": stmt})
            self.assertEqual(len(errs), 1, stmt)
            self.assertIn("platform", errs[0])

    def test_raw_window_handle_outside_platform(self):
        self.assertEqual(len(self.run_check({"render.rs": "use winit::raw_window_handle::HasWindowHandle;"})), 1)
        self.assertEqual(len(self.run_check({"render.rs": "use raw_window_handle::HasWindowHandle;"})), 1)

    def test_winit_platform_extension_outside_platform(self):
        errs = self.run_check({"render.rs": "use winit::platform::windows::WindowExtWindows;"})
        self.assertGreaterEqual(len(errs), 1)

    def test_plain_winit_type_is_not_flagged(self):
        # Hiện render dùng kiểu `winit::window::Window` để tạo surface wgpu; đó là quyết định thiết kế ngoài phạm vi script.
        self.assertEqual(self.run_check({"render.rs": "use winit::window::Window;"}), [])

    def test_nested_module_and_line_number(self):
        errs = self.run_check({"text/shape.rs": "fn a() {}\n\nuse objc2::rc::Id;"})
        self.assertIn(":3:", errs[0])

    def test_module_named_like_platform_prefix_not_exempt(self):
        self.assertEqual(len(self.run_check({"platform_extra.rs": "use windows::X;"})), 1)

    def test_comment_is_ignored(self):
        self.assertEqual(self.run_check({"render.rs": "// khong dung windows::X o day"}), [])

    def test_similar_identifier_not_flagged(self):
        self.assertEqual(self.run_check({"render.rs": "use crate::windows_layout::X; let jnix::y = 1;"}), [])

    def test_missing_dir(self):
        self.assertEqual(len(cb.check_os_api("khong-ton-tai")), 1)


class EndToEnd(unittest.TestCase):
    """Chạy script thật trên workspace giả (không cần mạng)."""

    def make(self, d, src_files, extra_dep=""):
        d = Path(d)
        (d / "crates/pavo-engine/src").mkdir(parents=True)
        (d / "Cargo.toml").write_text('[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n' + ROOT_LINTS, encoding="utf-8")
        (d / "crates/pavo-engine/Cargo.toml").write_text(
            f'[package]\nname = "pavo-engine"\nversion = "0.0.1"\nedition = "2024"\n[dependencies]\n{extra_dep}\n' + CRATE_LINTS, encoding="utf-8"
        )
        for rel, content in src_files.items():
            p = d / "crates/pavo-engine/src" / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text((FORBID if rel == "lib.rs" else "") + content, encoding="utf-8")

    def run_script(self, d):
        script = Path(cb.__file__).resolve()
        return subprocess.run(
            [sys.executable, str(script), "--root", str(d), "--no-cycle-allow"], capture_output=True, text=True, encoding="utf-8", timeout=CLI_TIMEOUT,
        )

    def test_clean_exit_0(self):
        with tempfile.TemporaryDirectory() as d:
            self.make(d, {"lib.rs": "pub mod platform;", "platform.rs": "use windows::X;"})
            r = self.run_script(d)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_violation_exit_1(self):
        with tempfile.TemporaryDirectory() as d:
            self.make(d, {"lib.rs": "pub mod render;", "render.rs": "use windows::X;"})
            r = self.run_script(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("render.rs:1", r.stdout)

    def test_engine_depends_on_ui_exit_1(self):
        with tempfile.TemporaryDirectory() as d:
            self.make(d, {"lib.rs": ""}, 'pavo-ui = { git = "https://example.com/pavo-ui", rev = "0000000" }')
            r = self.run_script(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("pavo-ui", r.stdout)

    def test_wrong_root_exit_2(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "Cargo.toml").write_text('[workspace]\nmembers = []\n', encoding="utf-8")
            self.assertEqual(self.run_script(d).returncode, 2)

    def test_broken_manifest_exit_2(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "Cargo.toml").write_text("not toml [", encoding="utf-8")
            self.assertEqual(self.run_script(d).returncode, 2)

    def test_cargo_metadata_is_bounded_and_a_timeout_or_missing_cargo_exits_2_naming_the_command(self):
        # hồi quy: `cargo metadata` có giới hạn chờ; hết giờ hay không thấy cargo thì thoát 2, nêu lệnh
        seen = {}

        def timeout(cmd, **kw):
            seen.update(kw)
            raise subprocess.TimeoutExpired(cmd, kw["timeout"])

        for fake, word in ((timeout, "quá 120 s"), (mock.Mock(side_effect=FileNotFoundError("cargo")), "không chạy được")):
            with self.subTest(word=word), mock.patch.object(cb.subprocess, "run", fake):
                err = io.StringIO()
                with contextlib.redirect_stderr(err):
                    self.assertEqual(cb.main(["--root", "."]), 2)
                self.assertIn("cargo metadata --format-version 1 --no-deps", err.getvalue())
                self.assertIn(word, err.getvalue())
        self.assertEqual(seen["timeout"], cb.CARGO_METADATA_TIMEOUT)


def write_tree(root, files):
    root = Path(root)
    for rel, content in files.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")
    return root


TODAY = cb.date(2026, 12, 10)


class ModuleCycles(unittest.TestCase):
    def check(self, files, allow=(), today=TODAY):
        with tempfile.TemporaryDirectory() as d:
            return cb.check_module_cycles(write_tree(d, files), today, list(allow))

    def test_acyclic_graph_is_clean(self):
        self.assertEqual(self.check({"lib.rs": "", "a.rs": "use crate::b::X;", "b.rs": "use crate::c::Y;", "c.rs": ""}), [])

    def test_two_module_cycle_is_an_error(self):
        errs = self.check({"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("a, b", errs[0])
        self.assertIn("a->b", errs[0])
        self.assertIn("b->a", errs[0])

    def test_three_module_cycle_is_one_error(self):
        errs = self.check({"a.rs": "use crate::b::X;", "b.rs": "use crate::c::X;", "c.rs": "use crate::a::X;"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("a, b, c", errs[0])

    def test_grouped_import_counts(self):
        files = {"a.rs": "use crate::{b::X, c::{Y, Z}};", "b.rs": "", "c.rs": "use crate::a::W;"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("a, c", errs[0])

    def test_path_in_expression_counts(self):
        self.assertEqual(len(self.check({"a.rs": "fn f() { crate::b::g(); }", "b.rs": "use crate::a::X;"})), 1)

    def test_submodule_files_belong_to_their_top_level_module(self):
        files = {"text.rs": "", "text/caret.rs": "use crate::index::X;", "index.rs": "use crate::text::Y;"}
        self.assertEqual(len(self.check(files)), 1)

    def test_same_module_reference_is_not_an_edge(self):
        self.assertEqual(self.check({"a.rs": "use crate::a::X;", "a/inner.rs": "use crate::a::Y;"}), [])

    def test_comments_and_cfg_test_modules_are_ignored(self):
        files = {
            "a.rs": "// use crate::b::X;\n/// crate::b::Y\nfn f() {}\n#[cfg(test)]\nmod tests {\n    use crate::b::Z;\n    fn t() { if true { } }\n}\n",
            "b.rs": "use crate::a::W;",
        }
        self.assertEqual(self.check(files), [])

    def test_code_after_cfg_test_module_still_counts(self):
        files = {"a.rs": "#[cfg(test)]\nmod tests { fn t() { } }\nuse crate::b::X;", "b.rs": "use crate::a::W;"}
        self.assertEqual(len(self.check(files)), 1)

    def test_known_cycle_with_reason_and_future_deadline_is_allowed(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"}
        allow = [{"modules": ("b", "a"), "reason": "tách sau", "until": "2027-03-31"}]
        self.assertEqual(self.check(files, allow), [])

    def test_exception_with_no_matching_cycle_is_an_error(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": ""}
        allow = [{"modules": ("a", "b"), "reason": "tách sau", "until": "2027-03-31"}]
        errs = self.check(files, allow)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("không còn khớp", errs[0])

    def test_exception_listing_more_modules_than_the_real_cycle_is_an_error(self):
        # vòng thật là a<->b; mục ngoại lệ còn ghi cả c (đã gỡ khỏi vòng) → vòng thật không được miễn, mục cũ bị báo
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;", "c.rs": "use crate::a::Z;"}
        allow = [{"modules": ("a", "b", "c"), "reason": "tách sau", "until": "2027-03-31"}]
        errs = self.check(files, allow)
        self.assertEqual(len(errs), 2, errs)
        self.assertTrue(any("không còn khớp" in e for e in errs))
        self.assertTrue(any("vòng phụ thuộc giữa module a, b" in e for e in errs))

    def test_expired_exception_is_an_error(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"}
        allow = [{"modules": ("a", "b"), "reason": "tách sau", "until": "2026-12-09"}]
        errs = self.check(files, allow)
        self.assertEqual(len(errs), 2, errs)  # quá hạn + vòng không còn được miễn
        self.assertTrue(any("quá hạn" in e for e in errs))

    def test_exception_expiring_today_is_still_valid(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"}
        allow = [{"modules": ("a", "b"), "reason": "tách sau", "until": "2026-12-10"}]
        self.assertEqual(self.check(files, allow), [])

    def test_exception_without_reason_or_bad_date_is_invalid(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"}
        for entry in (
            {"modules": ("a", "b"), "reason": "  ", "until": "2027-01-01"},
            {"modules": ("a", "b"), "reason": "x", "until": "ngày mai"},
            {"modules": ("a", "b"), "reason": "x"},
        ):
            errs = self.check(files, [entry])
            self.assertGreaterEqual(len(errs), 2, (entry, errs))

    def test_cycle_that_grows_beyond_the_exception_is_an_error(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y; use crate::c::Z;", "c.rs": "use crate::b::W;"}
        allow = [{"modules": ("a", "b"), "reason": "tách sau", "until": "2027-03-31"}]
        errs = self.check(files, allow)
        self.assertEqual(len(errs), 2, errs)  # vòng mới a,b,c không được miễn + mục (a,b) không còn khớp
        self.assertTrue(any("a, b, c" in e for e in errs))
        self.assertTrue(any("không còn khớp" in e for e in errs))

    def test_extra_independent_cycle_is_still_reported(self):
        files = {"a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;", "c.rs": "use crate::d::X;", "d.rs": "use crate::c::Y;"}
        allow = [{"modules": ("a", "b"), "reason": "tách sau", "until": "2027-03-31"}]
        errs = self.check(files, allow)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("c, d", errs[0])

    def test_missing_src_dir(self):
        self.assertEqual(len(cb.check_module_cycles("/không/có/thư/mục", TODAY, [])), 1)

    def test_repo_default_exception_is_well_formed(self):
        for entry in cb.CYCLE_ALLOW:
            self.assertTrue(entry["reason"].strip())
            cb.date.fromisoformat(entry["until"])
            self.assertGreater(len(entry["modules"]), 1)


class PublicApiLeaks(unittest.TestCase):
    LIB = "pub mod api;\nmod hidden;\npub use hidden::Shown;\n"

    def check(self, files, allow=()):
        files = {"lib.rs": self.LIB, **files}
        with tempfile.TemporaryDirectory() as d:
            return cb.check_public_api(write_tree(d, files), allow)

    def test_clean_api(self):
        self.assertEqual(self.check({"api.rs": "pub fn f(x: f32) -> u32 { 0 }\npub struct S { pub a: f32, b: u8 }"}), [])

    def test_pub_fn_with_wgpu_path_in_signature(self):
        errs = self.check({"api.rs": "pub fn device() -> wgpu::Device { todo!() }"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("api.rs:1", errs[0])
        self.assertIn("wgpu", errs[0])

    def test_multiline_signature_and_winit_param(self):
        errs = self.check({"api.rs": "pub fn f(\n    a: u8,\n    w: &winit::window::Window,\n) {}"})
        self.assertEqual(len(errs), 1, errs)

    def test_imported_bare_name_in_signature_is_a_leak(self):
        errs = self.check({"api.rs": "use wgpu::{Device, Queue};\npub fn f(q: &Queue) {}"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("Queue", errs[0])

    def test_alias_binds_only_the_alias(self):
        files = {"api.rs": "use winit::keyboard::NamedKey as WinitNamed;\npub enum NamedKey { Enter }\npub fn f(n: WinitNamed) {}"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)  # chỉ `f` (nhắc WinitNamed); enum cùng tên gốc không bị gắn nhầm
        self.assertIn("`fn f`", errs[0])

    def test_pub_field_leak_but_private_field_ok(self):
        self.assertEqual(len(self.check({"api.rs": "pub struct S { pub d: wgpu::Device }"})), 1)
        self.assertEqual(self.check({"api.rs": "pub struct S { d: wgpu::Device, pub n: u8 }"}), [])

    def test_enum_variant_payload_leak(self):
        self.assertEqual(len(self.check({"api.rs": "pub enum E { A(winit::event::Event<()>), B }"})), 1)

    def test_type_alias_and_trait_header(self):
        self.assertEqual(len(self.check({"api.rs": "pub type D = wgpu::Device;"})), 1)
        self.assertEqual(len(self.check({"api.rs": "pub trait T: wgpu::WasmNotSend { fn f(&self); }"})), 1)

    def test_pub_crate_and_private_items_are_not_api(self):
        files = {"api.rs": "pub(crate) fn f() -> wgpu::Device { todo!() }\nfn g() -> wgpu::Queue { todo!() }"}
        self.assertEqual(self.check(files), [])

    def test_private_module_item_not_reexported_is_not_checked(self):
        self.assertEqual(self.check({"hidden.rs": "pub struct Hidden { pub d: wgpu::Device }\npub struct Shown { pub n: u8 }"}), [])

    def test_reexported_item_of_private_module_is_checked(self):
        errs = self.check({"hidden.rs": "pub struct Shown { pub d: wgpu::Device }"})
        self.assertEqual(len(errs), 1, errs)

    def test_body_of_function_is_not_part_of_signature(self):
        self.assertEqual(self.check({"api.rs": "pub fn f() -> u8 {\n    let _d: wgpu::Device = todo!();\n    0\n}"}), [])

    def test_comments_are_ignored(self):
        self.assertEqual(self.check({"api.rs": "/// trả về wgpu::Device\npub fn f() -> u8 { 0 }"}), [])

    def test_cfg_test_module_is_ignored(self):
        self.assertEqual(self.check({"api.rs": "#[cfg(test)]\nmod tests { pub fn f() -> wgpu::Device { todo!() } }"}), [])

    def test_allow_list_exempts_one_item_with_file_and_name(self):
        files = {"api.rs": "pub fn device() -> wgpu::Device { todo!() }\npub fn queue() -> wgpu::Queue { todo!() }"}
        errs = self.check(files, ["api.rs:device"])
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("queue", errs[0])

    ANDROID_USE = "pub use winit::platform::android::activity::AndroidApp;\n"
    ANDROID_LIB = {"lib.rs": "pub mod platform;\n", "platform/mod.rs": "pub mod android;\n"}

    def android(self, text, name="platform/android.rs"):
        return self.check({**self.ANDROID_LIB, name: text})

    def test_android_app_reexport_and_its_use_in_a_signature_are_allowed(self):
        self.assertEqual(self.android(self.ANDROID_USE + "pub fn run(app: AndroidApp) {}"), [])

    def test_android_exception_is_only_for_that_file(self):
        errs = self.android(self.ANDROID_USE, "platform/other.rs")
        self.assertEqual(len(errs), 1, errs)
        errs = self.check({"api.rs": self.ANDROID_USE})
        self.assertEqual(len(errs), 1, errs)

    def test_android_exception_does_not_cover_other_types(self):
        errs = self.android(self.ANDROID_USE + "pub fn run(app: AndroidApp, w: &winit::window::Window) {}")
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("`fn run`", errs[0])
        errs = self.android(self.ANDROID_USE + "pub use winit::event_loop::EventLoop;")
        self.assertEqual(len(errs), 1, errs)
        errs = self.android("pub use winit::platform::android::activity::{AndroidApp, MainEvent};")
        self.assertEqual(len(errs), 1, errs)

    def test_pub_use_of_wgpu_in_lib_is_an_error(self):
        with tempfile.TemporaryDirectory() as d:
            errs = cb.check_public_api(write_tree(d, {"lib.rs": "pub use wgpu::Device;"}))
        self.assertEqual(len(errs), 1, errs)

    def test_glam_types_are_a_leak_like_wgpu_and_winit(self):
        # ADR 0020 QĐ-10: ma trận ở API công khai là `[[f32; 4]; 4]`.
        for text in (
            "pub fn f(m: glam::Mat4) {}",
            "use glam::{DMat4, Mat4};\npub struct S { pub m: Mat4 }",
            "use glam::Vec3 as V;\npub enum E { A(V) }",
            "pub use glam::Mat4;",
            "pub use glam;",
        ):
            errs = self.check({"api.rs": text})
            self.assertEqual(len(errs), 1, (text, errs))
            self.assertIn("glam", errs[0])
        for stmt in ("pub use glam::Mat4;", "pub use glam;"):
            errs = self.check({"lib.rs": self.LIB + stmt})
            self.assertEqual(len(errs), 1, (stmt, errs))

    def test_tray_crates_are_a_leak_too(self):
        for crate, ty in (
            ("windows_sys", "HWND"), ("zbus", "Connection"),
        ):
            for text in (
                f"pub fn f(m: {crate}::{ty}) {{}}",
                f"use {crate}::{ty};\npub struct S {{ pub m: {ty} }}",
                f"pub use {crate}::{ty};",
            ):
                errs = self.check({"api.rs": text})
                self.assertEqual(len(errs), 1, f"{text!r}: {errs}")
                self.assertIn(crate, errs[0])
            self.assertEqual(self.check({"api.rs": f"use {crate}::{ty};\npub struct S {{ m: {ty} }}"}), [])

    def test_accesskit_types_are_a_leak(self):
        for crate, ty in (("accesskit", "Node"), ("accesskit_windows", "SubclassingAdapter")):
            errs = self.check({"api.rs": f"use {crate}::{ty};\npub fn f(value: {ty}) {{}}"})
            self.assertEqual(len(errs), 1, crate)
            self.assertIn(ty, errs[0])

    def test_the_file_dialog_and_clipboard_crates_stay_in_platform(self):
        errs = self.check({"api.rs": "pub fn f(d: rfd::FileDialog) {}"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("rfd", errs[0])
        for crate in ("rfd", "clipboard_win"):
            with tempfile.TemporaryDirectory() as tmp:
                src = Path(tmp)
                (src / "platform").mkdir()
                (src / "platform" / "a.rs").write_text(f"use {crate}::X;", encoding="utf-8")
                self.assertEqual(cb.check_os_api(src), [])
                (src / "runtime.rs").write_text(f"use {crate}::X;", encoding="utf-8")
                self.assertEqual(len(cb.check_os_api(src)), 1, crate)

    def test_glam_inside_the_engine_is_not_a_leak(self):
        text = "use glam::Mat4;\npub struct S { m: Mat4, pub n: u8 }\npub(crate) fn f(m: Mat4) {}\npub fn g() { let _ = Mat4::IDENTITY; }"
        self.assertEqual(self.check({"api.rs": text}), [])

    def test_missing_lib_rs(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(len(cb.check_public_api(d)), 1)

    # Các dạng `use`/`extern crate`/trait từng lọt, cho cả ba crate (dùng glam và wgpu làm mẫu).
    def assert_rejected(self, text, where="api.rs"):
        for crate, ty in (("glam", "Mat4"), ("wgpu", "Device")):
            src = text.replace("CRATE", crate).replace("TYPE", ty)
            errs = self.check({where: self.LIB + src if where == "lib.rs" else src})
            self.assertEqual(len(errs), 1, (src, errs))

    def test_crate_alias_in_signature(self):
        self.assert_rejected("use CRATE as g;\npub fn f(m: g::TYPE) {}")
        self.assert_rejected("use CRATE::{self as g};\npub fn f(m: g::TYPE) {}")
        self.assert_rejected("extern crate CRATE as g;\npub fn f(m: g::TYPE) {}")
        self.assert_rejected("use CRATE as g;\nuse g::TYPE as T;\npub struct S { pub m: T }")

    def test_glob_import(self):
        self.assert_rejected("use CRATE::*;\npub fn f(m: TYPE) {}")
        self.assert_rejected("use ::CRATE::{sub::*};\npub fn f(m: TYPE) {}")

    def test_pub_use_forms(self):
        for stmt in (
            "pub use ::CRATE::TYPE;",
            "pub use ::CRATE;",
            "pub use {CRATE::TYPE};",
            "pub use {CRATE as g};",
            "pub use {std::fmt, CRATE::TYPE};",
            "pub extern crate CRATE;",
            "pub extern crate CRATE as g;",
            "use CRATE as g;\npub use g::TYPE;",
        ):
            self.assert_rejected(stmt)
            self.assert_rejected(stmt, "lib.rs")

    def test_pub_use_in_private_module_reexported_by_lowercase_alias(self):
        lib = "mod hidden;\npub use hidden::g;\n"
        errs = self.check({"lib.rs": lib, "hidden.rs": "pub use glam as g;"})
        self.assertEqual(len(errs), 1, errs)

    def test_trait_method_signatures(self):
        self.assert_rejected("pub trait T { fn f(&self, m: CRATE::TYPE); }")
        self.assert_rejected("use CRATE::TYPE;\npub trait T {\n    fn a(&self) {}\n    fn f(&self) -> TYPE;\n}")
        self.assert_rejected("pub trait T { type A: Into<CRATE::TYPE>; }")

    def test_trait_default_body_is_not_part_of_signature(self):
        text = "use glam::Mat4;\npub trait T {\n    fn f(&self) -> u8 {\n        if true { let _ = Mat4::IDENTITY; }\n        0\n    }\n}"
        self.assertEqual(self.check({"api.rs": text}), [])

    def test_private_and_test_only_imports_are_not_leaks(self):
        text = "pub(crate) use glam::Mat4;\nuse wgpu::util::DeviceExt as _;\nuse winit::window;\npub fn f(window: u8) {}"
        self.assertEqual(self.check({"api.rs": text}), [])
        files = {"api.rs": "#[cfg(test)]\nmod tests;", "api/tests.rs": "use glam::*;"}
        self.assertEqual(self.check(files), [])

    # Lỗ 1: `;` trong `[T; N]` hay `{` trong `<{ N }>` cắt chữ ký giữa chừng.
    def test_semicolon_or_brace_inside_signature_does_not_cut_it(self):
        for text in (
            "pub fn f(a: [u8; 4], m: CRATE::TYPE) {}",
            "pub fn f(a: [[f32; 4]; 4]) -> CRATE::TYPE { todo!() }",
            "pub fn f(a: W<{ 1 + 1 }>, m: CRATE::TYPE) {}",
            "pub struct S<const N: usize> where [u8; N]: X { pub m: CRATE::TYPE }",
            "pub trait T: Into<[u8; 4]> { fn f(&self, m: CRATE::TYPE); }",
            "pub trait T { fn f(&self, a: [u8; 4], m: CRATE::TYPE); }",
        ):
            self.assert_rejected(text)

    def test_signature_still_ends_at_its_own_semicolon(self):
        text = "pub const A: bool = 1 < 2;\nfn g(m: glam::Mat4) {}\npub type B = [u8; 4];\nfn h(d: wgpu::Device) {}"
        self.assertEqual(self.check({"api.rs": text}), [])

    # Lỗ 2: bí danh hay `type` khai ở tệp khác.
    def test_alias_or_type_declared_in_another_file(self):
        for decl, use in (
            ("pub type M = CRATE::TYPE;", "use crate::other::M;\npub fn f(m: M) {}"),
            ("pub type M = CRATE::TYPE;", "pub fn f(m: crate::other::M) {}"),
            ("use CRATE::TYPE;\npub type M = Vec<TYPE>;", "use super::other::M;\npub struct S { pub m: M }"),
            ("pub use CRATE::TYPE as M;", "use crate::other::M;\npub fn f(m: M) {}"),
            ("pub use CRATE as g;", "use crate::other::g;\npub fn f(m: g::TYPE) {}"),
            ("pub use CRATE as g;", "use crate::other as o;\npub fn f(m: o::g::TYPE) {}"),
            ("pub use CRATE::TYPE as M;", "use crate::other::*;\npub fn f(m: M) {}"),
            ("pub type A = CRATE::TYPE;\npub type M = A;", "pub type N = crate::other::M;"),
        ):
            src = lambda t: t.replace("CRATE", "glam").replace("TYPE", "Mat4")
            errs = self.check({"lib.rs": self.LIB + "mod other;\n", "other.rs": src(decl), "api.rs": src(use)})
            self.assertEqual(len(errs), 1, (decl, use, errs))
            self.assertIn("api.rs", errs[0])

    def test_pub_use_of_an_alias_from_another_file(self):
        files = {"lib.rs": self.LIB + "mod other;\n", "other.rs": "pub use glam::Mat4 as M;", "api.rs": "pub use crate::other::M;"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("api.rs:1", errs[0])

    def test_private_type_alias_in_the_same_file(self):
        self.assert_rejected("type M = CRATE::TYPE;\npub fn f(m: M) {}")

    def test_same_name_elsewhere_is_not_a_leak(self):
        files = {
            "lib.rs": self.LIB + "mod other;\nmod own;\n",
            "other.rs": "pub type M = glam::Mat4;\npub use wgpu::Device;",
            "own.rs": "pub struct M;\npub struct Device;",
            "api.rs": "use crate::own::{Device, M};\nuse crate::other::*;\npub fn f(m: M, d: Device) {}",
        }
        self.assertEqual(self.check(files), [])

    def test_associated_type_in_impl_does_not_taint_the_name(self):
        text = "struct W;\nimpl std::ops::Deref for W {\n    type Target = glam::Mat4;\n}\npub struct Target;\npub fn f(t: Target) {}"
        self.assertEqual(self.check({"api.rs": text}), [])

    # Lỗ 3: `pub use h::*` từ module riêng tư.
    def test_glob_reexport_of_private_module(self):
        lib = "pub mod api;\nmod h;\npub use h::*;\n"
        for files in (
            {"h.rs": "pub fn f(m: glam::Mat4) {}"},
            {"h.rs": "pub struct S { pub m: glam::Mat4 }"},
            {"h.rs": "pub use glam::Mat4;"},
            {"h.rs": "mod inner;\npub use inner::*;", "h/inner.rs": "pub fn f(m: glam::Mat4) {}"},
            {"h.rs": "mod inner;\npub use inner::f;", "h/inner.rs": "pub fn f(m: glam::Mat4) {}"},
            {"h.rs": "pub mod sub;", "h/sub.rs": "pub fn f(m: glam::Mat4) {}"},
        ):
            errs = self.check({"lib.rs": lib, "api.rs": "", **files})
            self.assertEqual(len(errs), 1, (files, errs))

    def test_glob_reexport_in_a_public_module_or_of_an_inline_module(self):
        files = {"lib.rs": self.LIB + "mod h;\n", "api.rs": "pub use crate::h::*;", "h.rs": "pub fn f(m: glam::Mat4) {}"}
        self.assertEqual(len(self.check(files)), 1)
        lib = "mod h {\n    pub fn f(m: glam::Mat4) {}\n}\npub use h::*;\n"
        errs = self.check({"lib.rs": lib})
        self.assertEqual(len(errs), 1, errs)

    def test_clean_or_non_public_glob_is_allowed(self):
        lib = "pub mod api;\nmod h;\npub use h::*;\n"
        h = "pub fn f(m: u8) {}\npub(crate) fn g(m: glam::Mat4) {}\nmod inner;\npub(crate) use inner::*;"
        files = {"lib.rs": lib, "api.rs": "", "h.rs": h, "h/inner.rs": "pub fn f(m: glam::Mat4) {}"}
        self.assertEqual(self.check(files), [])

    # Mục `pub` ở gốc `lib.rs`, trường con trỏ hàm, `pub use` từ module riêng, `pub mod` nội tuyến.
    def test_pub_item_written_in_the_root_of_lib_rs(self):
        for text in (
            "pub fn f(m: CRATE::TYPE) {}",
            "use CRATE::TYPE;\npub struct S { pub m: TYPE }",
            "pub type M = CRATE::TYPE;",
        ):
            self.assert_rejected(text, "lib.rs")

    def test_non_public_code_in_lib_rs_is_not_api(self):
        lib = (
            self.LIB + "pub(crate) fn f(m: glam::Mat4) {}\nfn g(m: glam::Mat4) {}\n"
            "mod own {\n    pub fn f(m: glam::Mat4) {}\n}\n"
            "#[cfg(test)]\npub mod t {\n    pub fn f(m: glam::Mat4) {}\n}\n"
        )
        self.assertEqual(self.check({"lib.rs": lib}), [])

    def test_fn_pointer_field(self):
        for text in (
            "pub struct S { pub f: fn() -> CRATE::TYPE }",
            "pub struct S { pub a: u8, pub f: Option<fn(u8) -> CRATE::TYPE> }",
            "pub struct S { pub f: Box<dyn Fn() -> Vec<CRATE::TYPE>> }",
        ):
            self.assert_rejected(text)

    def test_private_field_after_a_fn_pointer_field_is_still_private(self):
        self.assertEqual(self.check({"api.rs": "pub struct S { pub f: fn() -> u8, d: wgpu::Device }"}), [])

    def test_glob_reexport_of_an_enum(self):
        h = "pub enum E { A(glam::Mat4) }"
        for files in (
            {"lib.rs": self.LIB + "mod h;\n", "api.rs": "pub use crate::h::E::*;", "h.rs": h},
            {"lib.rs": "pub mod api;\nmod h;\npub use h::E::*;\n", "api.rs": "", "h.rs": h},
        ):
            errs = self.check(files)
            self.assertEqual(len(errs), 1, (files, errs))
            self.assertIn("`enum E`", errs[0])

    def test_named_reexport_from_a_public_module(self):
        for decl in ("pub struct S { pub m: glam::Mat4 }", "pub fn S(m: glam::Mat4) {}"):
            files = {"lib.rs": self.LIB + "mod h;\n", "api.rs": "pub use crate::h::S;", "h.rs": decl}
            errs = self.check(files)
            self.assertEqual(len(errs), 1, (decl, errs))
            self.assertIn("h.rs:1", errs[0])
        files = {"lib.rs": "mod h;\npub use h::f;\n", "h.rs": "pub fn f(m: glam::Mat4) {}"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)

    def test_named_reexport_of_a_module_from_a_public_module(self):
        files = {
            "lib.rs": self.LIB + "mod h;\n", "api.rs": "pub use crate::h::sub;",
            "h.rs": "pub mod sub;", "h/sub.rs": "pub fn f(m: glam::Mat4) {}",
        }
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)

    def test_named_reexport_in_a_private_module_is_not_api(self):
        files = {"lib.rs": self.LIB + "mod h;\nmod own;\n", "own.rs": "pub use crate::h::f;", "h.rs": "pub fn f(m: glam::Mat4) {}"}
        self.assertEqual(self.check(files), [])

    def test_inline_pub_mod_in_lib_rs(self):
        for text in (
            "pub mod a {\n    pub fn f(m: CRATE::TYPE) {}\n}",
            "pub mod a {\n    pub mod b {\n        pub struct S { pub m: CRATE::TYPE }\n    }\n}",
        ):
            self.assert_rejected(text, "lib.rs")
        lib = self.LIB + "mod h;\npub mod a {\n    pub use crate::h::f;\n}\n"
        errs = self.check({"lib.rs": lib, "h.rs": "pub fn f(m: glam::Mat4) {}"})
        self.assertEqual(len(errs), 1, errs)


class ImplLeaks(unittest.TestCase):
    """Phương thức `impl` của kiểu re-export đích danh từ module riêng tư, và kiểu liên kết."""

    LIB = "pub mod api;\nmod hidden;\npub use hidden::Shown;\n"
    SHOWN = "pub struct Shown;\n"

    def check(self, files, allow=()):
        with tempfile.TemporaryDirectory() as d:
            return cb.check_public_api(write_tree(d, {"lib.rs": self.LIB, "api.rs": "", **files}), allow)

    def assert_one(self, files, needle):
        errs = self.check(files)
        self.assertEqual(len(errs), 1, (files, errs))
        self.assertIn(needle, errs[0])

    def assert_clean(self, files):
        self.assertEqual(self.check(files), [], files)

    def test_method_of_named_reexport(self):
        for body in (
            "impl Shown {\n    pub fn d(&self) -> wgpu::Device { todo!() }\n}",
            "use wgpu::Device;\nimpl Shown {\n    pub const fn d(d: &Device) {}\n}",
            "impl<'a> Shown {\n    pub async fn d(&'a self, w: winit::window::Window) {}\n}",
        ):
            self.assert_one({"hidden.rs": self.SHOWN + body}, "`fn d`")
        self.assert_one({"hidden.rs": self.SHOWN + "impl Shown {\n    pub const D: glam::Mat4 = todo!();\n}"}, "`const D`")

    def test_impl_written_in_another_module(self):
        for head in ("use super::Shown;\nimpl Shown", "impl super::Shown", "impl crate::hidden::Shown",
                     "use crate::Shown as S;\nimpl S", "type A = super::Shown;\nimpl A"):
            child = head + " {\n    pub fn d() -> wgpu::Device { todo!() }\n}"
            self.assert_one({"hidden.rs": "mod more;\n" + self.SHOWN, "hidden/more.rs": child}, "more.rs")

    def test_method_of_type_named_reexport_from_a_public_module(self):
        files = {
            "lib.rs": "pub mod api;\nmod h;\n", "api.rs": "pub use crate::h::S;",
            "h.rs": "pub struct S;\nimpl S {\n    pub fn d() -> wgpu::Device { todo!() }\n}",
        }
        self.assert_one(files, "`fn d`")

    def test_impl_that_is_not_public_api_is_allowed(self):
        leak = "(d: wgpu::Device) {}"
        for body in (
            f"impl Shown {{\n    pub(crate) fn a{leak}\n    fn b{leak}\n}}",
            f"pub struct Other;\nimpl Other {{\n    pub fn a{leak}\n}}",
            f"#[cfg(test)]\nimpl Shown {{\n    pub fn a{leak}\n}}",
            "impl Shown {\n    pub fn a() { let _d: wgpu::Device = todo!(); }\n}",
            f"pub(crate) trait P {{ fn a{leak[:-3]}; type T; }}\nimpl P for Shown {{\n    type T = wgpu::Device;\n    fn a{leak}\n}}",
        ):
            self.assert_clean({"hidden.rs": self.SHOWN + body})

    def test_method_in_a_public_module_is_reported_once(self):
        self.assert_one({"api.rs": "pub struct W;\nimpl W {\n    pub fn d() -> wgpu::Device { todo!() }\n}"}, "`fn d`")

    def test_associated_type_of_a_trait_impl(self):
        body = "impl std::ops::Deref for Shown {\n    type Target = wgpu::Device;\n    fn deref(&self) -> &Self::Target { todo!() }\n}"
        self.assert_one({"hidden.rs": self.SHOWN + body}, "`type Target`")
        api = "pub struct W;\nuse glam::Mat4;\nimpl Iterator for W {\n    type Item = Vec<Mat4>;\n}"
        self.assert_one({"api.rs": api}, "`type Item`")

    def test_associated_type_of_a_public_crate_trait(self):
        files = {
            "api.rs": "pub trait T { type A; }\n",
            "hidden.rs": "use crate::api::T;\n" + self.SHOWN + "impl T for Shown {\n    type A = wgpu::Device;\n}",
        }
        self.assert_one(files, "`type A`")

    def test_trait_impl_method_signature(self):
        body = "impl From<wgpu::Error> for Shown {\n    fn from(e: wgpu::Error) -> Self { todo!() }\n}"
        self.assert_one({"hidden.rs": self.SHOWN + body}, "`fn from`")

    def test_allow_list_applies_to_impl_items(self):
        body = "impl Shown {\n    pub fn d() -> wgpu::Device { todo!() }\n}"
        self.assertEqual(self.check({"hidden.rs": self.SHOWN + body}, ["hidden.rs:d"]), [])


class ModulesEndToEnd(unittest.TestCase):
    def run_on(self, files):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "Cargo.toml").write_text('[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n' + ROOT_LINTS, encoding="utf-8")
            write_tree(root / "crates/pavo-engine", {"Cargo.toml": '[package]\nname = "pavo-engine"\nversion = "0.0.1"\nedition = "2024"\n' + CRATE_LINTS})
            write_tree(root / "crates/pavo-engine/src", {**files, "lib.rs": FORBID + files["lib.rs"]})
            script = Path(cb.__file__).resolve()
            return subprocess.run(
                [sys.executable, str(script), "--root", str(root), "--no-cycle-allow"], capture_output=True, text=True, encoding="utf-8", timeout=CLI_TIMEOUT,
            )

    def test_cycle_makes_script_fail(self):
        r = self.run_on({"lib.rs": "mod a;\nmod b;", "a.rs": "use crate::b::X;", "b.rs": "use crate::a::Y;"})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("vòng phụ thuộc", r.stdout)

    def test_api_leak_makes_script_fail(self):
        r = self.run_on({"lib.rs": "pub mod api;", "api.rs": "pub fn d() -> wgpu::Device { todo!() }"})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("api.rs:1", r.stdout)

    def test_clean_tree_passes(self):
        r = self.run_on({"lib.rs": "pub mod api;\nmod core;", "api.rs": "use crate::core::X;\npub fn f() {}", "core.rs": ""})
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class RealTree(unittest.TestCase):
    def test_cycle_allow_matches_the_real_dependency_graph(self):
        src = Path(cb.__file__).resolve().parent.parent / "crates/pavo-engine/src"
        self.assertTrue(src.is_dir(), src)
        self.assertEqual(cb.check_module_cycles(src, TODAY), [])


class LayerRules(unittest.TestCase):
    def check(self, files, rules=None):
        with tempfile.TemporaryDirectory() as d:
            return cb.check_layers(write_tree(d, files), rules)

    CLEAN = {
        "runtime/mod.rs": "use crate::error::Error;\nuse crate::geometry::Size;\n",
        "headless.rs": "use crate::runtime::Context;\nuse crate::offscreen::OffscreenRenderer;\nuse crate::error::Error;\n",
        "platform.rs": "use crate::runtime::Context;\nuse winit::event::Event;\n",
        "gpu/mod.rs": "use crate::runtime::time::Clock;\nuse wgpu::Device;\n",
        "offscreen.rs": "use crate::gpu::Gpu;\nuse wgpu::Texture;\n",
        "error.rs": "", "geometry.rs": "",
    }

    def test_clean_layering_is_ok(self):
        self.assertEqual(self.check(self.CLEAN), [])

    def test_runtime_importing_platform_is_an_error_with_file_and_line(self):
        files = {**self.CLEAN, "runtime/loop_state.rs": "use crate::error::Error;\nuse crate::platform::Window;\n"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("loop_state.rs:2", errs[0])
        self.assertIn("lớp `runtime` import `crate::platform`", errs[0])

    def test_runtime_importing_each_gpu_module_is_an_error(self):
        for mod in ("gpu", "offscreen", "headless"):
            with self.subTest(mod=mod):
                errs = self.check({**self.CLEAN, "runtime/x.rs": f"use crate::{mod}::T;\n"})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn(f"crate::{mod}", errs[0])

    def test_runtime_importing_gpu_submodule_paths_is_an_error(self):
        # `crate::gpu::context::Gpu` và `crate::gpu::{...}` đều là cạnh tới module `gpu`
        for stmt in ("use crate::gpu::context::Gpu;", "use crate::{gpu::target::T, error::Error};", "fn f() { crate::gpu::draw(); }"):
            with self.subTest(stmt=stmt):
                errs = self.check({**self.CLEAN, "runtime/x.rs": stmt + "\n"})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("crate::gpu", errs[0])

    def test_headless_importing_gpu_directly_is_an_error_but_offscreen_is_the_documented_exception(self):
        errs = self.check({**self.CLEAN, "headless.rs": self.CLEAN["headless.rs"] + "use crate::gpu::Gpu;\n"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("lớp `headless` import `crate::gpu`", errs[0])
        self.assertEqual(self.check(self.CLEAN), [])  # CLEAN có headless -> offscreen: hợp lệ

    def test_gpu_and_offscreen_may_depend_on_runtime_but_runtime_may_not_depend_on_them(self):
        files = {**self.CLEAN, "gpu/draw.rs": "use crate::runtime::time::Clock;\nuse wgpu::Queue;\n", "offscreen.rs": "use crate::gpu::Gpu;\nuse crate::runtime::Context;\n"}
        self.assertEqual(self.check(files), [])
        errs = self.check({**files, "runtime/y.rs": "use crate::offscreen::Image;\n"})
        self.assertEqual(len(errs), 1, errs)

    def test_old_module_names_are_not_part_of_the_rules_any_more(self):
        # render/frame/text_render/viewport/gpu_timer nay nằm trong `gpu/`: không còn là module cấp cao để cấm
        self.assertEqual(set(cb._GPU_MODULES), {"gpu", "offscreen"})

    def test_grouped_and_inline_crate_paths_are_caught(self):
        errs = self.check({**self.CLEAN, "runtime/x.rs": "use crate::{error::Error, gpu::Gpu};\nfn f() { crate::platform::run(); }\n"})
        self.assertEqual(len(errs), 2, errs)

    def test_forbidden_branch_after_a_raw_identifier_or_unknown_token_is_caught_at_its_line(self):
        # hồi quy (chặn): `r#Error` làm tokenizer dừng ở `#`, nhánh `gpu` sau dấu phẩy bị bỏ sót.
        # Dòng: parser báo dòng của lá; đường bản cũ báo dòng mở nhóm `crate::{` (cả hai đều được báo).
        cases = {
            "use crate::{error::r#Error, gpu::Gpu};\n": {1},
            "use crate::{r#error::Error, r#gpu::Gpu};\n": {1},
            "use crate::{error::{r#Error, r#type}, gpu::{self}};\n": {1},
            "use crate::{\n    error::r#Error, // x\n    /* y */ gpu::Gpu,\n};\n": {1, 3},
            "use super::super::{error::r#Error, gpu::Gpu};\n": {1},
            "use crate::{error::Error, @ gpu::Gpu};\n": {1},  # token lạ: không dừng im lặng
            "use crate @ ::{\n    gpu::Gpu};\n": {2},  # parser không đọc được: tên module trong câu lỗi vẫn là cạnh
            "macro_rules! m {\n    ($t:ident) => { use $crate::{$t, gpu::Gpu}; };\n}\n": {2},
        }
        for stmt, lines in cases.items():
            with self.subTest(stmt=stmt):
                errs = self.check({**self.CLEAN, "runtime/x.rs": stmt})
                self.assertTrue(errs, stmt)
                self.assertTrue(all("lớp `runtime` import `crate::gpu`" in e for e in errs), errs)
                self.assertEqual({int(re.search(r"x\.rs:(\d+):", e).group(1)) for e in errs}, lines, errs)

    def test_super_alias_and_reexport_paths_are_caught(self):
        # đồ thị dùng chung (rust_scan): `super::super::x`, bí danh của gốc crate, tên re-export ở lib.rs
        cases = {
            "use super::super::platform::W;\n": "crate::platform",
            "use crate as root;\nfn f() { root::gpu::g(); }\n": "crate::gpu",
        }
        for stmt, hit in cases.items():
            with self.subTest(stmt=stmt):
                errs = self.check({**self.CLEAN, "runtime/x.rs": stmt})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn(hit, errs[0])
        files = {**self.CLEAN, "lib.rs": "mod runtime;\nmod platform;\npub use platform::Window;\n", "runtime/x.rs": "fn f(_: crate::Window) {}\n"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("x.rs:1", errs[0])

    def test_test_only_file_edges_are_ignored_but_external_crates_are_still_checked(self):
        # tệp nạp dưới `#[cfg(test)] mod tests;` không tạo cạnh (như `#[cfg(test)] mod tests { }` nội tuyến), nhưng
        # phần "crate ngoài" vẫn quét mọi tệp của lớp như trước (không nới luật)
        files = {
            **self.CLEAN,
            "lib.rs": "mod runtime;\n",
            "runtime/mod.rs": self.CLEAN["runtime/mod.rs"] + "#[cfg(test)]\nmod tests;\n",
            "runtime/tests.rs": "use crate::platform::P;\nuse winit::X;\n",
        }
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("tests.rs:2", errs[0])
        self.assertIn("crate ngoài `winit`", errs[0])

    def test_file_loaded_in_test_and_production_is_still_checked_in_either_order(self):
        # hồi quy (chặn 1): `#[cfg(test)] #[path] mod fixture;` khai báo trước không che bản production
        fixture = '#[cfg(test)]\n#[path = "runtime/worker.rs"]\nmod fixture;\n'
        for lib in (fixture + "mod runtime;\nmod platform;\n", "mod runtime;\nmod platform;\n" + fixture):
            with self.subTest(lib=lib):
                files = {
                    **self.CLEAN, "lib.rs": lib, "runtime/mod.rs": "mod worker;\n",
                    "runtime/worker.rs": "use crate::platform::Window;\nuse winit::X;\n",
                }
                errs = self.check(files)
                self.assertEqual(len(errs), 2, errs)
                self.assertIn("worker.rs:1: lớp `runtime` import `crate::platform`", errs[0])
                self.assertIn("worker.rs:2: lớp `runtime` dùng crate ngoài `winit`", errs[1])

    def test_inline_target_module_in_lib_rs_is_caught(self):
        # Module đích nội tuyến ở lib.rs, kể cả mod nội tuyến lồng
        lib = "mod runtime;\nmod gpu {\n    pub fn draw() {}\n    pub mod inner {\n        pub fn d() {}\n    }\n}\n"
        for stmt in ("fn f() { crate::gpu::draw(); }\n", "fn f() { crate::gpu::inner::d(); }\n", "use crate::gpu::inner;\n"):
            with self.subTest(stmt=stmt):
                errs = self.check({"lib.rs": lib, "runtime.rs": stmt})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("runtime.rs:1: lớp `runtime` import `crate::gpu`", errs[0])

    def test_inline_layer_module_in_lib_rs_is_checked(self):
        lib = "mod platform;\nmod runtime {\n    mod inner {\n        use crate::platform::W;\n        use winit::X;\n    }\n}\n"
        errs = self.check({"lib.rs": lib, "platform.rs": ""})
        self.assertEqual(len(errs), 2, errs)
        self.assertIn("lib.rs:4: lớp `runtime` import `crate::platform`", errs[0])
        self.assertIn("lib.rs:5: lớp `runtime` dùng crate ngoài `winit`", errs[1])

    def test_file_under_layer_directory_loaded_from_another_module_is_still_checked(self):
        # như bộ quét cũ (module theo đường dẫn): `src/runtime/x.rs` nạp bằng `#[path]` từ platform vẫn thuộc lớp runtime
        files = {
            **self.CLEAN, "lib.rs": "mod runtime;\nmod platform;\n",
            "platform.rs": '#[path = "runtime/shim.rs"]\nmod shim;\n', "runtime/shim.rs": "use crate::platform::W;\nuse winit::X;\n",
        }
        errs = self.check(files)
        self.assertEqual(len(errs), 2, errs)
        self.assertIn("shim.rs:1", errs[0])
        self.assertIn("shim.rs:2", errs[1])

    def test_crate_root_names_that_are_not_declared_modules_still_count(self):
        # tên sau `crate::` không quy được về module khai báo (bí danh crate ngoài, module do macro sinh): giữ theo chữ
        for lib in ("mod runtime;\npub use wgpu as gpu;\n", "mod runtime;\nmacro_rules! m { () => { mod gpu {} } }\nm!();\n"):
            with self.subTest(lib=lib):
                errs = self.check({"lib.rs": lib, "runtime.rs": "fn f() { crate::gpu::Device::new(); }\n"})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("import `crate::gpu`", errs[0])

    def test_runtime_using_winit_or_wgpu_is_an_error(self):
        for stmt in ("use winit::dpi::LogicalSize;", "fn f(_: wgpu::Device) {}", "use wgpu;", "extern crate winit;"):
            with self.subTest(stmt=stmt):
                errs = self.check({**self.CLEAN, "runtime/x.rs": stmt + "\n"})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("crate ngoài", errs[0])

    def test_headless_may_use_runtime_and_offscreen_but_not_platform_or_gpu(self):
        self.assertEqual(self.check(self.CLEAN), [])
        for mod in ("platform", "gpu"):
            with self.subTest(mod=mod):
                errs = self.check({**self.CLEAN, "headless.rs": self.CLEAN["headless.rs"] + f"use crate::{mod}::T;\n"})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("lớp `headless`", errs[0])

    def test_headless_using_winit_or_wgpu_directly_is_an_error(self):
        errs = self.check({**self.CLEAN, "headless.rs": self.CLEAN["headless.rs"] + "fn f(_: wgpu::Queue) {}\n"})
        self.assertEqual(len(errs), 1, errs)

    def test_headless_as_directory_module_is_covered(self):
        files = {k: v for k, v in self.CLEAN.items() if k != "headless.rs"}
        files["headless/mod.rs"] = "use crate::runtime::Context;\n"
        files["headless/frames.rs"] = "use crate::gpu::Gpu;\n"
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("frames.rs:1", errs[0])

    def test_platform_and_render_may_use_winit_wgpu_and_runtime(self):
        self.assertEqual(self.check(self.CLEAN), [])  # platform/gpu dùng winit/wgpu và runtime: một chiều, hợp lệ

    def test_comments_and_cfg_test_modules_are_ignored(self):
        files = {**self.CLEAN, "runtime/x.rs": "// use crate::platform::P;\n/// wgpu::Device\n#[cfg(test)]\nmod tests {\n    use crate::gpu::R;\n    use winit::X;\n}\n"}
        self.assertEqual(self.check(files), [])

    def test_code_after_cfg_test_module_still_counts(self):
        files = {**self.CLEAN, "runtime/x.rs": "#[cfg(test)]\nmod tests { fn t() {} }\nuse crate::platform::P;\n"}
        self.assertEqual(len(self.check(files)), 1)

    def test_inner_cfg_test_of_an_inline_module_covers_only_that_module(self):
        # hồi quy (chặn): `#![cfg(test)]` trong `mod fixture { }` không làm cả tệp thành test-only
        fixture = "mod fixture {\n    #![cfg(test)]\n    use crate::platform::P;\n    mod deeper;\n}\n"
        for layout in ("runtime.rs", "runtime/mod.rs"):
            with self.subTest(layout=layout):
                files = {
                    **{k: v for k, v in self.CLEAN.items() if not k.startswith("runtime/")},
                    "lib.rs": "mod runtime;\nmod gpu;\nmod platform;\n",
                    layout: fixture + "use crate::gpu::Gpu;\n",
                    "runtime/fixture/deeper.rs": "use crate::offscreen::Image;\n",
                }
                errs = self.check(files)
                self.assertEqual(len(errs), 1, errs)
                self.assertIn(f"{layout}:6: lớp `runtime` import `crate::gpu`", errs[0])

    def test_leading_inner_cfg_test_still_makes_the_whole_file_test_only(self):
        files = {**self.CLEAN, "runtime/x.rs": "//! Tải thử.\n#![allow(dead_code)]\n#![cfg(test)]\nuse crate::gpu::Gpu;\n"}
        self.assertEqual(self.check(files), [])

    def test_test_only_field_with_several_type_parameters_is_skipped_and_the_next_field_kept(self):
        # Dấu `,` trong `Result<(), X>` không kết thúc trường test-only
        files = {**self.CLEAN, "runtime/x.rs": "struct S {\n    #[cfg(test)]\n    probe: Result<(), crate::gpu::Gpu>,\n    real: crate::platform::W,\n}\n"}
        errs = self.check(files)
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("x.rs:4: lớp `runtime` import `crate::platform`", errs[0])

    def test_other_modules_are_not_constrained_by_the_layer_rules(self):
        files = {**self.CLEAN, "text.rs": "use crate::platform::P;\nuse wgpu::X;\n"}
        self.assertEqual(self.check(files), [])

    def test_names_that_only_contain_a_forbidden_word_are_not_flagged(self):
        files = {**self.CLEAN, "runtime/x.rs": "use crate::platform_neutral::T;\nuse crate::renderer_trait::T;\nlet winit_like = 1; let wgpu_ish = 2;\n"}
        self.assertEqual(self.check(files), [])

    def test_missing_layer_module_is_not_an_error_in_fake_trees(self):
        self.assertEqual(self.check({"a.rs": "use crate::b::X;", "b.rs": ""}), [])

    def test_custom_rules_override_defaults(self):
        rules = {"a": {"forbid": ("b",), "external": (), "reason": "thử"}}
        errs = self.check({"a.rs": "use crate::b::X;", "b.rs": ""}, rules)
        self.assertEqual(len(errs), 1)
        self.assertIn("thử", errs[0])

    def test_missing_src_dir_is_reported(self):
        self.assertEqual(len(cb.check_layers("/khong/co/thu/muc")), 1)

    def test_layer_modules_named_in_rules_exist_in_the_real_tree(self):
        # nếu đổi tên/xoá `runtime` hay `headless`, luật sẽ âm thầm hết tác dụng: test này bắt điều đó
        src = Path(cb.__file__).resolve().parent.parent / "crates/pavo-engine/src"
        for layer in cb.LAYER_RULES:
            self.assertTrue((src / f"{layer}.rs").is_file() or (src / layer / "mod.rs").is_file(), layer)

    def test_real_tree_satisfies_the_layer_rules(self):
        src = Path(cb.__file__).resolve().parent.parent / "crates/pavo-engine/src"
        self.assertEqual(cb.check_layers(src), [])


class TextLibrary(unittest.TestCase):
    def run_check(self, files):
        with tempfile.TemporaryDirectory() as d:
            write_tree(Path(d), files)
            return cb.check_text_library(d)

    def test_the_barrier_may_name_the_library(self):
        files = {
            "src/text/cosmic.rs": "use cosmic_text::{Font, fontdb};\npub(super) struct Open(Font);",
            "src/text/cosmic/laid.rs": "use cosmic_text::Buffer;",
            "src/text/cosmic/tests.rs": "fn f(k: cosmic_text::CacheKey) {}",
            "src/text/mod.rs": "mod cosmic;\nuse cosmic::Open;\n// cosmic_text\n/// [`cosmic_text::Font`]\nconst S: &str = \"cosmic_text::Font\";",
        }
        self.assertEqual(self.run_check(files), [])

    def test_every_other_file_is_refused_with_its_line(self):
        for rel in (
            "src/text/mod.rs", "src/text/cosmic_more.rs", "src/gpu/cosmic.rs", "src/gpu/text/cosmic/a.rs", "tests/a.rs",
            "examples/a.rs",
        ):
            for code in (
                "use cosmic_text::Font;", "use ::cosmic_text as ct;", "fn f(k: &cosmic_text::CacheKey) {}",
                "extern crate cosmic_text;", "use {std::fmt, cosmic_text::fontdb};", "#[cfg(test)]\nmod t { use cosmic_text::Font; }",
            ):
                errs = self.run_check({rel: "\n" + code})
                self.assertEqual(len(errs), 1, (rel, code, errs))
                line = 3 if "cfg(test)" in code else 2
                self.assertIn(f"{rel}:{line}:", errs[0])

    def test_similar_names_are_not_the_library(self):
        self.assertEqual(self.run_check({"src/a.rs": "use my_cosmic_text::A; use cosmic_text2::B; use super::cosmic::C;"}), [])

    def test_the_barrier_must_not_pass_its_types_on(self):
        for code in (
            "pub(super) use cosmic_text::Font;", "pub use cosmic_text::fontdb::{self, ID};", "pub(crate) use {cosmic_text as ct};",
            "pub(super) type Id = cosmic_text::fontdb::ID;", "pub(in crate::text) type M = Map<u8,\n cosmic_text::Font>;",
        ):
            errs = self.run_check({"src/text/cosmic/laid.rs": code})
            self.assertEqual(len(errs), 1, (code, errs))
            self.assertIn("laid.rs:1:", errs[0])
        self.assertEqual(self.run_check({"src/text/cosmic.rs": "type Id = cosmic_text::fontdb::ID;"}), [])

    def test_each_library_has_its_own_barrier(self):
        ink = "use swash::zeno::{self, Mask};\nfn f(d: zeno::Command) -> swash::CacheKey {}"
        self.assertEqual(self.run_check({"src/text/old_ink.rs": ink}), [])
        for rel in ("src/text/cosmic.rs", "src/text/draw.rs", "src/text/draw/tests.rs", "tests/a.rs"):
            errs = self.run_check({rel: ink})
            self.assertEqual(len(errs), 4, rel)
            self.assertIn("src/text/old_ink.rs", errs[0])
        self.assertEqual(len(self.run_check({"src/text/old_ink.rs": "use cosmic_text::Font;"})), 1)
        self.assertEqual(len(self.run_check({"src/text/old_ink.rs": "pub(super) use swash::scale::Render;"})), 1)
        self.assertEqual(len(self.run_check({"src/text/old_ink.rs": "pub(super) type M = zeno::Mask;"})), 1)

    def test_a_renamed_dependency_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            engine = pkg("pavo-engine", manifest=str(Path(d) / "Cargo.toml"))
            engine["dependencies"] = [{"name": "cosmic-text", "rename": None}]
            self.assertEqual(cb.check_workspace_text_library({"packages": [engine]}), [])
            engine["dependencies"] = [{"name": "cosmic-text", "rename": "ct"}]
            self.assertEqual(len(cb.check_workspace_text_library({"packages": [engine]})), 1)

    def test_the_real_barrier_exists_and_the_tree_is_clean(self):
        crate = Path(__file__).resolve().parents[1] / "crates/pavo-engine"
        for library, barrier in cb.TEXT_BARRIERS.items():
            self.assertIn(library, (crate / f"{barrier}.rs").read_text(encoding="utf-8"))
        self.assertEqual(cb.check_text_library(crate), [])


class StdInstant(unittest.TestCase):
    def check(self, files):
        with tempfile.TemporaryDirectory() as d:
            return cb.check_std_instant(write_tree(d, files))

    SEAM = "pub use std::time::Instant;\n"

    def test_seam_may_name_std_instant(self):
        self.assertEqual(self.check({"lib.rs": "pub mod time;\nmod gpu;", "time.rs": self.SEAM, "gpu.rs": "use crate::time::Instant;"}), [])

    def test_each_spelling_outside_the_seam_is_an_error_with_file_and_line(self):
        for stmt in (
            "use std::time::Instant;",
            "use std::time::{Duration, Instant};",
            "use std::time::{\n    Duration,\n    Instant,\n};",
            "use std::time::*;",
            "use std::{sync::Arc, time::Instant};",
            "use std::{time::{Duration, Instant}};",
            "fn f() { let _ = std::time::Instant::now(); }",
            "fn f() -> std :: time :: Instant { todo!() }",
            # Định danh thô là cùng tên.
            "use std::time::r#Instant;",
            "use r#std::r#time::{r#Instant};",
            "fn f() { let _ = std::time::r#Instant::now(); }",
            # Bí danh không đổi mục được nhập.
            "use std::time::Instant as I;",
            "use std::time::{Duration as D, Instant as I};",
            "use std::time::{self, Instant};",
            "use std::{time::Instant};",
            "use ::std::time::Instant;",
            "use ::std::{time::{self as t, Instant}};",
            "pub(crate) use std::time::Instant;",
            "fn f() { let _ = ::std::time::Instant::now(); }",
            "fn f() -> Option<::std::time::Instant> { None }",
            # Fail-safe: câu `use` parser không phân tích trọn mà có `Instant` bị báo.
            # (`%` làm hỏng bí danh; parser đọc tiếp `Instant` thành lá riêng, không còn là `std::time::Instant`.)
            "use std::time::Duration as % Instant;",
            "use std::time::{Duration, Instant",
        ):
            with self.subTest(stmt=stmt):
                errs = self.check({"lib.rs": "pub mod time;\nmod gpu;", "time.rs": self.SEAM, "gpu.rs": "\n" + stmt})
                self.assertEqual(len(errs), 1, errs)
                self.assertIn("gpu.rs:2", errs[0])
                self.assertIn("crate::time::Instant", errs[0])

    def test_nested_file_is_checked(self):
        errs = self.check({"lib.rs": "mod runtime;", "runtime/mod.rs": "mod scheduler;", "runtime/scheduler.rs": "use std::time::Instant;"})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("runtime/scheduler.rs:1", errs[0])

    def test_seam_path_is_exact(self):
        # Một tệp khác tên `time.rs` ở thư mục con không phải seam.
        errs = self.check({"lib.rs": "mod runtime;", "runtime/mod.rs": "mod time;", "runtime/time.rs": self.SEAM})
        self.assertEqual(len(errs), 1, errs)

    def test_other_std_time_items_are_fine(self):
        self.assertEqual(
            self.check({"lib.rs": "mod a;", "a.rs": "use std::time::Duration;\nuse std::time::{Duration as D, SystemTime};\nuse crate::time::Instant;"}),
            [],
        )

    def test_alias_named_instant_is_not_std_instant(self):
        # Mục được nhập là `Duration`, `Instant` chỉ là tên bí danh.
        for stmt in (
            "use std::time::{Duration as Instant};",
            "use std::time::Duration as Instant;",
            "use std::{time::{Duration as Instant, SystemTime}};",
            "use crate::time::{self as t, Instant};\nfn f() -> t::Instant { todo!() }",
            "fn f() -> other::std::time::Instant { todo!() }",
        ):
            with self.subTest(stmt=stmt):
                self.assertEqual(self.check({"lib.rs": "mod a;", "a.rs": stmt}), [])

    def test_two_statements_two_errors(self):
        errs = self.check({"lib.rs": "mod a;", "a.rs": "use std::time::Instant;\nuse std::time::r#Instant as I;\n"})
        self.assertEqual([e.split(": ")[0].rsplit("/", 1)[-1] for e in errs], ["a.rs:1", "a.rs:2"], errs)

    def test_similar_identifiers_are_fine(self):
        self.assertEqual(self.check({"lib.rs": "mod a;", "a.rs": "use std::time::InstantLike;\nuse mystd::time::Instant;"}), [])

    def test_comments_strings_and_cfg_test_are_ignored(self):
        src = (
            "// use std::time::Instant;\n"
            "/// `std::time::Instant::now()` panic trên wasm32.\n"
            'const S: &str = "std::time::Instant";\n'
            "#[cfg(test)]\nmod tests {\n    use std::time::Instant;\n}\n"
        )
        self.assertEqual(self.check({"lib.rs": "mod a;", "a.rs": src}), [])

    def test_code_after_cfg_test_module_still_counts(self):
        src = "#[cfg(test)]\nmod tests {\n    use std::time::Instant;\n}\nuse std::time::Instant;\n"
        errs = self.check({"lib.rs": "mod a;", "a.rs": src})
        self.assertEqual(len(errs), 1, errs)
        self.assertIn("a.rs:5", errs[0])

    def test_test_only_file_is_ignored(self):
        files = {"lib.rs": "mod a;", "a.rs": "#[cfg(test)]\nmod bench;\n", "a/bench.rs": "use std::time::Instant;\n"}
        self.assertEqual(self.check(files), [])

    def test_missing_dir(self):
        self.assertEqual(len(cb.check_std_instant("/nonexistent/src")), 1)


class StdInstantEndToEnd(unittest.TestCase):
    run_on = ModulesEndToEnd.run_on

    def test_std_instant_outside_seam_makes_script_fail(self):
        r = self.run_on({"lib.rs": "pub mod time;\nmod gpu;", "time.rs": StdInstant.SEAM, "gpu.rs": "use std::time::Instant;"})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("gpu.rs:1", r.stdout)

    def test_seam_only_passes_script(self):
        r = self.run_on({"lib.rs": "pub mod time;\nmod gpu;", "time.rs": StdInstant.SEAM, "gpu.rs": "use crate::time::Instant;"})
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class LayersEndToEnd(unittest.TestCase):
    run_on = ModulesEndToEnd.run_on

    def test_layer_violation_makes_script_fail(self):
        r = self.run_on({"lib.rs": "mod runtime;\nmod platform;", "runtime/mod.rs": "use crate::platform::W;", "platform.rs": ""})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("lớp `runtime` import `crate::platform`", r.stdout)

    def test_winit_in_runtime_makes_script_fail(self):
        r = self.run_on({"lib.rs": "mod runtime;", "runtime/mod.rs": "use winit::dpi::LogicalSize;"})
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("winit", r.stdout)

    def test_clean_layering_passes_script(self):
        r = self.run_on({"lib.rs": "mod runtime;\nmod platform;", "runtime/mod.rs": "", "platform.rs": "use crate::runtime::C;\nuse winit::X;"})
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class UnsafeCode(unittest.TestCase):
    """ADR 0024 QĐ-3: `unsafe` chỉ ở năm tệp `win32.rs` và một tệp `foreign.rs`, và cấu hình lint canh nó còn nguyên."""

    WIN32 = "src/platform/tray/windows/win32.rs"
    PARENT = "src/platform/tray/windows.rs"
    OTHER_WIN32 = "src/platform/instance/windows/win32.rs"
    OTHER_PARENT = "src/platform/instance/windows.rs"
    BLOCK = "pub fn f() { unsafe { g() } }"

    def check(self, files=None, root_toml=ROOT_LINTS, crate_toml=CRATE_LINTS, lib=FORBID):
        with tempfile.TemporaryDirectory() as d:
            crate = Path(d) / "crates/pavo-engine"
            write_tree(d, {"Cargo.toml": root_toml})
            write_tree(crate, {"Cargo.toml": crate_toml, "src/lib.rs": lib, **(files or {})})
            return cb.check_unsafe(d, crate)

    def assert_one(self, errs, *words):
        self.assertEqual(len(errs), 1, errs)
        for word in words:
            self.assertIn(word, errs[0])

    def test_tree_without_unsafe_is_clean(self):
        self.assertEqual(self.check(), [])

    def test_the_one_module_may_use_unsafe(self):
        for decl in (
            "#[allow(unsafe_code)]\nmod win32;",
            "#[allow(unsafe_code)] // Win32\n#[deny(clippy::undocumented_unsafe_blocks)]\npub(super) mod win32;",
        ):
            self.assertEqual(self.check({self.PARENT: decl, self.WIN32: self.BLOCK}), [], decl)

    def test_the_second_module_has_an_allow_of_its_own(self):
        allow = "#[allow(unsafe_code)]\nmod win32;\n"
        both = {self.PARENT: allow, self.WIN32: self.BLOCK, self.OTHER_PARENT: allow, self.OTHER_WIN32: self.BLOCK}
        self.assertEqual(self.check(both), [])
        self.assert_one(self.check({**both, self.OTHER_PARENT: allow + allow}), "instance/windows.rs:3:", "một lần")
        self.assert_one(self.check({"src/platform/instance.rs": allow}), "instance.rs:1:", "unsafe_code")

    def test_unsafe_anywhere_else_in_the_crate_is_an_error(self):
        for rel in (
            self.PARENT, self.OTHER_PARENT, "src/platform/instance/active.rs", "src/platform/tray/linux.rs", "src/platform/win32.rs", "src/gpu/mod.rs", "src/undeclared.rs",
            "tests/a.rs", "tests/common/mod.rs", "examples/b/main.rs", "benches/c.rs", "build.rs",
        ):
            self.assert_one(self.check({rel: "\n" + self.BLOCK}), f"{rel}:2:", "unsafe")

    def test_every_form_of_unsafe_counts_even_in_tests(self):
        for text in (
            "unsafe fn f() {}", "unsafe impl Send for S {}", 'unsafe extern "C" {}', "#[unsafe(no_mangle)]\npub fn f() {}",
            "#[cfg(test)]\nmod tests { fn f() { unsafe { g() } } }", "macro_rules! m { () => { unsafe { g() } } }",
        ):
            self.assert_one(self.check({"src/a.rs": text}), "a.rs:")

    def test_comments_strings_and_similar_names_are_ignored(self):
        text = (
            '// unsafe\n/* unsafe /* unsafe */ */\n/// #[unsafe(no_mangle)]\n//! allow(unsafe_code)\n'
            'const A: &str = "unsafe allow(unsafe_code)";\nconst B: &str = r#"unsafe"#;\nfn unsafe_free() {}\n'
        )
        self.assertEqual(self.check({"src/a.rs": text}), [])

    def test_lowering_the_lint_elsewhere_is_an_error(self):
        for attr in (
            "#[allow(unsafe_code)]", "#![allow(unsafe_code)]", "#[allow(dead_code, unsafe_code)]", "#[expect(unsafe_code)]",
            "#[warn(unsafe_code)]", "#[cfg_attr(windows, allow(unsafe_code))]", '#[allow ( unsafe_code , reason = "x" )]',
        ):
            for rel in ("src/a.rs", "tests/a.rs", "examples/a.rs", self.WIN32):
                self.assert_one(self.check({rel: attr + "\nmod win32;"}), f"{rel}:1:", "unsafe_code")

    def test_the_allow_must_sit_on_the_declaration_of_the_module(self):
        for text in (
            "#![allow(unsafe_code)]\nmod win32;", "#[allow(unsafe_code)]\nmod other;", "#[allow(unsafe_code)]\nmod win32 {}",
            "#[allow(unsafe_code)]\nfn f() {}\nmod win32;", "#[expect(unsafe_code)]\nmod win32;",
            "#[cfg_attr(windows, allow(unsafe_code))]\nmod win32;",
        ):
            self.assert_one(self.check({self.PARENT: text}), "windows.rs:1:", "unsafe_code")

    def test_the_module_that_opens_files_may_use_unsafe_and_nothing_beside_it(self):
        folder = "src/platform/open_file"
        allow = "#[allow(unsafe_code)]\nmod win32;\n"
        call = "fn f() { unsafe { g() } }"
        self.assertEqual(self.check({f"{folder}/windows.rs": allow, f"{folder}/windows/win32.rs": call}), [])
        for rel in ("rules.rs", "linux.rs", "command.rs", "windows.rs"):
            self.assert_one(self.check({f"{folder}/{rel}": call}), f"{rel}:1:", "`unsafe`")

    def test_the_module_of_the_windows_clipboard_may_use_unsafe_and_nothing_beside_it(self):
        parent = "src/platform/clipboard_windows.rs"
        allow = "#[cfg(windows)]\n#[allow(unsafe_code)]\nmod win32;\n"
        call = "fn f() { unsafe { g() } }"
        self.assertEqual(self.check({parent: allow, "src/platform/clipboard_windows/win32.rs": call}), [])
        for rel in (parent, "src/platform/clipboard_windows/tests.rs", "src/platform/clipboard.rs", "src/platform/clipboard_image.rs"):
            self.assert_one(self.check({rel: call}), f"{rel}:1:", "`unsafe`")

    def test_the_module_of_the_windows_file_dialog_may_use_unsafe_and_nothing_beside_it(self):
        folder = "src/platform/file_dialog"
        allow = "#[cfg(windows)]\n#[allow(unsafe_code)]\nmod win32;\n"
        call = "fn f() { unsafe { g() } }"
        self.assertEqual(self.check({f"{folder}/windows.rs": allow, f"{folder}/windows/win32.rs": call}), [])
        for rel in (f"{folder}.rs", f"{folder}/windows.rs", f"{folder}/windows/tests.rs", f"{folder}/linux.rs", f"{folder}/linux/portal.rs", f"{folder}/with_rfd.rs"):
            self.assert_one(self.check({rel: call}), f"{rel}:1:", "`unsafe`")

    def test_the_module_of_the_wayland_window_may_use_unsafe_and_nothing_beside_it(self):
        folder = "src/platform/file_dialog/linux"
        allow = "#[allow(unsafe_code)]\nmod foreign;\n"
        call = "fn f() { unsafe { g() } }"
        self.assertEqual(self.check({f"{folder}/wayland.rs": allow, f"{folder}/wayland/foreign.rs": call}), [])
        for rel in (f"{folder}.rs", f"{folder}/wayland.rs", f"{folder}/foreign.rs", f"{folder}/tests/wayland.rs", "src/platform/clipboard_linux/wayland.rs"):
            self.assert_one(self.check({rel: call}), f"{rel}:1:", "`unsafe`")

    def test_each_parent_may_only_open_its_own_module(self):
        wayland = "src/platform/file_dialog/linux/wayland.rs"
        for rel, name in ((wayland, "win32"), (self.PARENT, "foreign")):
            self.assert_one(self.check({rel: f"#[allow(unsafe_code)]\nmod {name};"}), f"{rel}:1:", "unsafe_code")

    def test_the_allow_appears_at_most_once(self):
        once = "#[allow(unsafe_code)]\nmod win32;\n"
        self.assert_one(self.check({self.PARENT: once + once}), "windows.rs:3:", "một lần")

    def test_a_module_outside_the_crate_is_an_error(self):
        # Tệp ở ngoài crate không được quét, nên `unsafe` trong đó sẽ lọt.
        allow = "#[allow(unsafe_code)]"
        for rel, text in (
            (self.PARENT, allow + '\n#[path = "../../../../../outside.rs"]\nmod win32;'),
            (self.PARENT, '#[path = "../../../../../outside.rs"]\n' + allow + "\nmod win32;"),
            (self.PARENT, allow + '\n#[cfg_attr(windows, path = r"../../../../../outside.rs")]\nmod win32;'),
            ("src/platform/tray.rs", '#[path = "/outside/windows.rs"]\nmod windows;'),
            ("src/platform/tray.rs", '#[path = "..\\\\windows.rs"]\nmod windows;'),
            ("tests/a.rs", '#[path = "../../pavo-engine-2/b.rs"]\nmod b;'),
        ):
            self.assert_one(self.check({rel: text}), rel, "`path`")

    def test_a_module_elsewhere_in_the_crate_is_fine(self):
        files = {
            "tests/a.rs": '#[path = "../examples/b/mod.rs"]\nmod b;\n#[path = "a/c.rs"]\nmod c;',
            "src/a.rs": '// #[path = "../../../x.rs"]\nconst A: &str = "#[path = 1]";\nfn f() { let path = "/x"; }',
        }
        self.assertEqual(self.check(files), [])

    def test_raising_the_lint_is_fine(self):
        self.assertEqual(self.check({"src/a.rs": "#![forbid(unsafe_code)]\n#[deny(unsafe_code)]\nmod b;"}), [])

    def test_workspace_lint_must_be_deny(self):
        for toml in (
            "", "[workspace.lints.rust]\n", ROOT_LINTS.replace("deny", "allow"), ROOT_LINTS.replace("deny", "warn"),
            ROOT_LINTS.replace("deny", "forbid"), "# " + ROOT_LINTS.replace("\n", "\n# "),
            '[workspace.lints.clippy]\nunsafe_code = "deny"\n',
        ):
            self.assert_one(self.check(root_toml=toml), "Cargo.toml", "unsafe_code")
        self.assertEqual(self.check(root_toml='[ workspace.lints.rust ] # x\nunsafe_code="deny" # y\n'), [])

    def test_crate_must_inherit_the_workspace_lints(self):
        for toml in ("", "[lints]\nworkspace = false\n", "[package]\nworkspace = true\n", "[lints]\n# workspace = true\n"):
            self.assert_one(self.check(crate_toml=toml), "pavo-engine/Cargo.toml", "[lints]")

    def test_lib_rs_must_forbid_everywhere_else(self):
        line = FORBID.strip()
        for lib in (
            "", "// " + line, f"/*\n{line}\n*/", f'const A: &str = r#"\n{line}\n"#;', f"mod a {{\n{line}\n}}",
            line.replace("forbid", "deny"), line.replace("not(any(", "any((", 1), line.replace("windows", "unix"),
            line.replace(', feature = "file-dialog"', ""), line.replace('target_os = "linux"', "unix"),
        ):
            self.assert_one(self.check(lib=lib), "lib.rs", "forbid(unsafe_code)")
        self.assertEqual(self.check(lib="//! Doc.\n\n" + line + "\n\nmod a;\n"), [])

    def test_real_tree_is_guarded(self):
        root = Path(cb.__file__).resolve().parent.parent
        self.assertEqual(cb.check_unsafe(root, root / "crates/pavo-engine"), [])


class UnsafeCodeEndToEnd(unittest.TestCase):
    make, run_script = EndToEnd.make, EndToEnd.run_script

    def test_unsafe_in_an_integration_test_makes_script_fail(self):
        with tempfile.TemporaryDirectory() as d:
            self.make(d, {"lib.rs": "", "../tests/a.rs": "fn f() { unsafe { g() } }"})
            r = self.run_script(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("tests/a.rs:1", r.stdout)

    def test_missing_workspace_lint_makes_script_fail(self):
        with tempfile.TemporaryDirectory() as d:
            self.make(d, {"lib.rs": ""})
            manifest = Path(d) / "Cargo.toml"
            manifest.write_text(manifest.read_text(encoding="utf-8").replace("deny", "warn"), encoding="utf-8")
            r = self.run_script(d)
            self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
            self.assertIn("unsafe_code", r.stdout)


if __name__ == "__main__":
    unittest.main()
