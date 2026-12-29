//! Path 2D, phần thuần CPU: dựng path có kiểm tra và tessellation bằng `lyon_tessellation`. Bộ vẽ (`gpu/path.rs`)
//! giữ lưới qua khung và vẽ path của `Primitive::Path`.
//!
//! Kiểu của `lyon` được giấu hoàn toàn sau [`Path`]; API công khai chỉ có kiểu của Pavo. Path dùng
//! đơn vị dp. Tessellation là bước của renderer: nhận `scale` (dp → pixel vật lý, đổi một lần ở đây)
//! và `tolerance` tính theo **pixel vật lý**; kết quả là lưới tam giác ở pixel vật lý. Tolerance chỉ
//! điều khiển độ mịn của đường cong, **không phải** khử răng cưa (đó là việc của MSAA, `Msaa::X4`).
//!
//! Dữ liệu sai bị từ chối ngay khi dựng ([`PathBuilder::finish`], [`StrokeStyle::new`]) bằng
//! [`Error::InvalidPath`](crate::error::Error::InvalidPath), để không có `Path` không hợp lệ; tessellation không panic: lỗi của lyon và
//! lưới quá lớn đều thành `Err`.
//!
//! # Chặn chi phí tính toán của tessellation
//! Giới hạn lưới đầu ra (đỉnh, chỉ số) không chặn chi phí NỘI BỘ của lyon (làm phẳng đường cong,
//! quét cạnh). Nên trước khi gọi lyon, [`Path`] phải qua ba kiểm tra đầu vào (mỗi cái là `Err`, không
//! bao giờ treo): (1) `tolerance` trong `[MIN_TOLERANCE, MAX_TOLERANCE]` pixel; (2) `tolerance` không
//! nhỏ hơn `MIN_RELATIVE_TOLERANCE` lần kích thước path (độ chính xác `f32` không phân giải được
//! sai số nhỏ hơn thế); (3) ước lượng số bước làm phẳng, `sum(ceil(sqrt(chiều dài đa giác điều khiển /
//! tolerance)))` (+ phần nối/đầu nét tròn cho nét), không vượt `MAX_FLATTEN_STEPS`, nếu không là
//! `Error::Budget`. Số đo thời gian ở các test `stress_*` trong module này.
//!
//! Có mô hình công (đơn vị ≈ 1 ns bản release trên máy đo): công
//! của một path không vượt `U_PATH` (16.000.000), số cặp xa khi tô không vượt `MAX_CROSSING_PAIRS` (4.096), vượt thì
//! `Error::Budget`. Path tô có từ hai đa giác lồi trở lên được tách thành các phần có vùng trong rời nhau, tô riêng
//! (`Prepared::check_parts`); path tô khác chỉ tách khi vượt một trong hai trần đó, và khi
//! đó đỉnh chữ T được chèn vào cạnh bên kia (`tees`). Path
//! không vừa trần theo cách nào mới là lỗi. Trước khi tô, đỉnh của các đường con chỉ lệch nhau vì làm tròn `f32` được hàn
//! làm một (`Path::weld`). Mỗi `Path` có số nhận dạng riêng (cache của renderer dùng làm khoá) và hộp bao điểm điều khiển
//! tính sẵn khi dựng.

mod builder;
mod dash;
mod fill;
mod mesh;
mod prepare;
mod split;
mod style;
mod tees;
mod work;

#[cfg(test)]
pub(crate) use self::builder::content_compares;
pub use self::builder::{Path, PathBuilder};
pub use self::dash::Dash;
pub(crate) use self::fill::stroke_pixel_width;
pub(crate) use self::mesh::{Mesh, check_resolution};
pub(crate) use self::style::MeshStyle;
pub use self::style::{FillRule, LineCap, LineJoin, PathStyle, StrokeStyle};
#[cfg(test)]
pub(crate) use self::work::{MAX_CROSSING_PAIRS, U_PATH, WorkSplit, fill_front_units};
pub use self::work::{MAX_PATH_COORD, MAX_PATH_SEGMENTS};
pub(crate) use self::work::{
    MAX_PIXEL_COORD, MAX_TOLERANCE, MIN_RELATIVE_TOLERANCE, Stop, WorkMeter, offset_pixels,
};

#[cfg(test)]
mod dash_tests;
#[cfg(test)]
mod split_tests;

#[cfg(test)]
mod tests;
