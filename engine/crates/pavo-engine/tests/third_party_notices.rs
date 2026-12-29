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
