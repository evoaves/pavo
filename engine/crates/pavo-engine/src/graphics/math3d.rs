//! Véctơ và ma trận `f64` cho phần 3D (ADR 0020): đúng những phép mà camera, lưới và bản ghi vật cần.
//!
//! Ma trận xếp theo cột, nhân với véctơ cột ở bên phải. Thứ tự cộng, nhân giống `glam`, nên kết quả trùng từng bit với nó
//! ([`tests`]); đổi thứ tự là đổi kết quả.

use std::ops::{Mul, Sub};

#[cfg(test)]
pub(crate) mod tests;

/// Véctơ ba thành phần `f64`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DVec3 {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
}

impl DVec3 {
    pub(crate) const ZERO: Self = Self::new(0.0, 0.0, 0.0);

    #[inline]
    pub(crate) const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Từ `f32`, không mất gì.
    #[inline]
    pub(crate) fn from_f32(v: [f32; 3]) -> Self {
        let [x, y, z] = v.map(f64::from);
        Self::new(x, y, z)
    }

    /// Làm tròn về `f32`; số quá lớn thành vô cực.
    #[inline]
    pub(crate) fn to_f32(self) -> [f32; 3] {
        [self.x as f32, self.y as f32, self.z as f32]
    }

    #[inline]
    pub(crate) fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// Tích có hướng theo quy tắc tay phải.
    #[inline]
    pub(crate) fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - other.y * self.z,
            self.z * other.x - other.z * self.x,
            self.x * other.y - other.x * self.y,
        )
    }

    #[inline]
    pub(crate) fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Véctơ cùng hướng dài 1; `None` khi độ dài bằng 0, không hữu hạn, hoặc bình phương của nó tràn `f64`.
    #[inline]
    pub(crate) fn try_normalize(self) -> Option<Self> {
        // Nhân với nghịch đảo, không chia từng thành phần: hai cách làm tròn khác nhau.
        let scale = 1.0 / self.length();
        (scale.is_finite() && scale > 0.0).then(|| self * scale)
    }

    /// Như [`Self::try_normalize`], với véctơ 0 thay cho `None`.
    #[inline]
    pub(crate) fn normalize_or_zero(self) -> Self {
        self.try_normalize().unwrap_or(Self::ZERO)
    }

    /// Trị tuyệt đối lớn nhất trong ba thành phần.
    #[inline]
    pub(crate) fn max_abs(self) -> f64 {
        // Không dùng `f64::max`: nó bỏ qua NaN ở cả hai bên.
        let max = |a: f64, b: f64| if a > b { a } else { b };
        max(max(self.x.abs(), self.y.abs()), self.z.abs())
    }
}

impl Sub for DVec3 {
    type Output = Self;

    #[inline]
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for DVec3 {
    type Output = Self;

    #[inline]
    fn mul(self, k: f64) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}

/// Ma trận 4 × 4 `f64`: bốn cột, mỗi cột từ hàng đầu xuống.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DMat4(pub(crate) [[f64; 4]; 4]);

impl DMat4 {
    /// Từ `f32`, không mất gì.
    #[inline]
    pub(crate) fn from_f32(columns: &[[f32; 4]; 4]) -> Self {
        Self(columns.map(|column| column.map(f64::from)))
    }

    /// Các cột, làm tròn về `f32`; số quá lớn thành vô cực.
    #[inline]
    pub(crate) fn to_f32(self) -> [[f32; 4]; 4] {
        self.0.map(|column| column.map(|v| v as f32))
    }

    /// Ba thành phần đầu của cột `column`.
    #[inline]
    pub(crate) fn axis(self, column: usize) -> DVec3 {
        let [x, y, z, _] = self.0[column];
        DVec3::new(x, y, z)
    }
}

impl Mul for DMat4 {
    type Output = Self;

    /// `self * other` áp `other` trước.
    #[inline]
    fn mul(self, other: Self) -> Self {
        let [x, y, z, w] = self.0;
        let column = |c: [f64; 4]| {
            let at = |row: usize| x[row] * c[0] + y[row] * c[1] + z[row] * c[2] + w[row] * c[3];
            [at(0), at(1), at(2), at(3)]
        };
        let [a, b, c, d] = other.0;
        Self([column(a), column(b), column(c), column(d)])
    }
}
