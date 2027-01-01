//! Nén và giải nén DEFLATE (RFC 1951) cùng khung zlib (RFC 1950), và hai tổng kiểm CRC-32 và Adler-32.
//!
//! Dùng chung cho ảnh PNG (`graphics/image`) và tài liệu SVG nén gzip trong font (`text/svg`). Chỉ dùng thư viện chuẩn,
//! không `unsafe`. Dữ liệu vào là không tin được: hỏng hay cụt là lỗi, không panic, và công việc tỉ lệ với số byte vào
//! cộng số byte ra.

mod checksum;
mod deflate;
mod inflate;
mod table;
#[cfg(test)]
mod tests;

pub(crate) use checksum::{Adler32, crc32};
pub(crate) use deflate::ZlibWriter;
pub(crate) use inflate::{Codes, InflateError, Inflater, READER_BYTES, ZlibReader};
