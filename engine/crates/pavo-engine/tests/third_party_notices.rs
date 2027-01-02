//! Bản nhị phân Windows chứa mã lấy từ Chromium (ADR 0021 QĐ-3): dòng bản quyền và giấy phép của nó phải đi cùng SDK.

const NOTICES: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");

#[test]
fn the_notices_name_every_crate_with_chromium_code_and_both_copyright_lines() {
    for needed in [
        "`accesskit`",
        "`accesskit_consumer`",
        "`accesskit_windows`",
        "Copyright 2018 The Chromium Authors. All rights reserved.",
        "Copyright 2021 The Chromium Authors. All rights reserved.",
        "Redistributions in binary form must reproduce the above",
    ] {
        assert!(NOTICES.contains(needed), "thiếu: {needed}");
    }
}

/// Bảng ký tự sinh từ dữ liệu của Unicode: giấy phép đòi dòng bản quyền và điều khoản đi cùng.
#[test]
fn the_notices_have_the_licence_of_the_unicode_data() {
    for needed in [
        "`src/unicode/tables.rs`",
        "UNICODE LICENSE V3",
        "Unicode, Inc.",
        "this copyright and permission notice appear with all copies of the Data",
    ] {
        assert!(NOTICES.contains(needed), "thiếu: {needed}");
    }
}

/// `rfd` chỉ có mặt trên macOS (và các Unix khác Linux) khi bật feature `file-dialog`; giấy phép MIT đòi dòng bản quyền và điều khoản đi cùng bản nhị phân.
#[test]
fn the_notices_have_the_licence_of_the_file_dialogs() {
    for needed in [
        "`file-dialog`",
        "`rfd`",
        "Copyright (c) 2022 Bartłomiej Maryńczak",
        "The above copyright notice and this permission notice shall be included in all",
    ] {
        assert!(NOTICES.contains(needed), "thiếu: {needed}");
    }
}
