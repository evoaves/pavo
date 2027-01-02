//! Windows: shell mở tệp (ADR 0029 QĐ-2). Luật nằm ở `rules.rs`, lời gọi Win32 ở `win32.rs`.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use super::{Tell, rules};

#[allow(unsafe_code)]
mod win32;

pub(super) fn open(path: &Path, tell: Tell) {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    tell(rules::open(&units, || path.is_file(), win32::open));
}

pub(super) fn open_link(url: &str, tell: Tell) {
    tell(rules::open_link(url, win32::open));
}
