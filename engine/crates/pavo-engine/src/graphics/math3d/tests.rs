//! So từng bit phép tính 3D của engine với `glam` (chỉ có trong test), trên số ngẫu nhiên có hạt giống cố định.
//!
//! Không phép nào cần dung sai: `glam` tính các kiểu `f64` bằng mã thường, không dùng lệnh SIMD, và ở đây giữ đúng thứ tự cộng, nhân của nó.
//! Ngoại lệ duy nhất là NaN: chỉ đòi hai bên cùng là NaN, vì Rust không hứa dấu và các bit còn lại của NaN.

use super::*;
use crate::damage::model::Rng;

const ROUNDS: usize = 20_000;

impl From<DVec3> for glam::DVec3 {
    fn from(v: DVec3) -> Self {
        Self::new(v.x, v.y, v.z)
    }
}

impl From<DMat4> for glam::DMat4 {
    fn from(m: DMat4) -> Self {
        Self::from_cols_array_2d(&m.0)
    }
}

/// Số ngẫu nhiên cho test toán: một nửa số mảng chỉ có số thường, nửa kia lẫn 0, NaN, vô cực, số rất lớn và rất nhỏ.
pub(crate) struct Numbers(Rng);

impl Numbers {
    pub(crate) fn new(seed: u64) -> Self {
        Self(Rng::new(seed))
    }

    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.0.next_u64() % n
    }

    /// Số thường trong [−10, 10).
    pub(crate) fn tame(&mut self) -> f64 {
        ((self.0.next_u64() >> 11) as f64 / (1_u64 << 53) as f64 - 0.5) * 20.0
    }

    fn wild64(&mut self) -> f64 {
        const SPECIAL: [f64; 12] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            5.0e-324,
            1.0e-160,
        ];
        match self.below(8) {
            0 => SPECIAL[self.below(SPECIAL.len() as u64) as usize],
            1 => f64::from_bits(self.0.next_u64()),
            2 => self.tame() * 10.0_f64.powi(self.below(600) as i32 - 300),
            _ => self.tame(),
        }
    }

    fn wild32(&mut self) -> f32 {
        const SPECIAL: [f32; 12] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MAX,
            f32::MIN,
            f32::MIN_POSITIVE,
            1.0e-45,
            1.0e-20,
        ];
        match self.below(8) {
            0 => SPECIAL[self.below(SPECIAL.len() as u64) as usize],
            1 => f32::from_bits(self.0.next_u64() as u32),
            2 => (self.tame() * 10.0_f64.powi(self.below(76) as i32 - 38)) as f32,
            _ => self.tame() as f32,
        }
    }

    fn array64<const N: usize>(&mut self) -> [f64; N] {
        let wild = self.below(2) == 0;
        std::array::from_fn(|_| if wild { self.wild64() } else { self.tame() })
    }

    pub(crate) fn array32<const N: usize>(&mut self) -> [f32; N] {
        let wild = self.below(2) == 0;
        std::array::from_fn(|_| {
            if wild {
                self.wild32()
            } else {
                self.tame() as f32
            }
        })
    }

    fn vector(&mut self) -> DVec3 {
        let [x, y, z] = self.array64();
        DVec3::new(x, y, z)
    }

    /// Ma trận theo cột; một phần tư suy biến (hai cột trùng nhau, hoặc một cột bằng 0).
    fn matrix64(&mut self) -> [[f64; 4]; 4] {
        let mut m = self.array64::<16>().as_chunks::<4>().0.to_vec();
        match self.below(8) {
            0 => m[1] = m[0],
            1 => m[2] = [0.0; 4],
            _ => {}
        }
        [m[0], m[1], m[2], m[3]]
    }

    /// Như `matrix64`, với `f32`.
    pub(crate) fn matrix32(&mut self) -> [[f32; 4]; 4] {
        let mut m = self.array32::<16>().as_chunks::<4>().0.to_vec();
        match self.below(8) {
            0 => m[1] = m[0],
            1 => m[2] = [0.0; 4],
            _ => {}
        }
        [m[0], m[1], m[2], m[3]]
    }
}

/// Hai mảng giống nhau từng bit, kể cả dấu của số 0; NaN khớp với mọi NaN.
#[track_caller]
pub(crate) fn assert_same64(got: &[f64], want: &[f64]) {
    let same = |(a, b): (&f64, &f64)| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(same),
        "{got:?} khác {want:?}"
    );
}

/// Như [`assert_same64`], với `f32`.
#[track_caller]
pub(crate) fn assert_same32(got: &[f32], want: &[f32]) {
    let same = |(a, b): (&f32, &f32)| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(same),
        "{got:?} khác {want:?}"
    );
}

#[track_caller]
fn assert_vector(got: DVec3, want: glam::DVec3) {
    assert_same64(&glam::DVec3::from(got).to_array(), &want.to_array());
}

/// Đếm để biết dữ liệu có đủ cả kết quả hữu hạn lẫn không hữu hạn.
#[derive(Default)]
struct Seen {
    finite: usize,
    other: usize,
}

impl Seen {
    fn note(&mut self, finite: bool) {
        *(if finite {
            &mut self.finite
        } else {
            &mut self.other
        }) += 1;
    }

    #[track_caller]
    fn check(&self) {
        let least = ROUNDS / 20;
        let (finite, other) = (self.finite, self.other);
        assert!(finite > least && other > least, "{finite}, {other}");
    }
}

#[test]
fn vector_arithmetic_matches_glam_bit_for_bit() {
    let (mut numbers, mut seen) = (Numbers::new(1), Seen::default());
    for _ in 0..ROUNDS {
        let (a, b, k) = (numbers.vector(), numbers.vector(), numbers.wild64());
        let (ga, gb) = (glam::DVec3::from(a), glam::DVec3::from(b));
        assert_vector(a - b, ga - gb);
        assert_vector(a * k, ga * k);
        assert_vector(a.cross(b), ga.cross(gb));
        assert_same64(&[a.dot(b)], &[ga.dot(gb)]);
        assert_same64(&[a.length()], &[ga.length()]);
        assert_same64(&[a.max_abs()], &[ga.abs().max_element()]);
        seen.note(ga.dot(gb).is_finite());
    }
    seen.check();
}

#[test]
fn normalizing_matches_glam_bit_for_bit_and_refuses_the_same_vectors() {
    let (mut numbers, mut seen) = (Numbers::new(2), Seen::default());
    let special = [
        [0.0; 3],
        [-0.0; 3],
        [f64::NAN, 1.0, 0.0],
        [f64::INFINITY, 0.0, 0.0],
        // Bình phương tràn, hoặc về 0.
        [1.0e200, 0.0, 0.0],
        [1.0e-200, 0.0, 0.0],
        // Mọi `f32` khác 0 vẫn chuẩn hoá được.
        [f64::from(f32::MAX); 3],
        [f64::from(f32::from_bits(1)), 0.0, 0.0],
    ];
    let special = special.map(|[x, y, z]| DVec3::new(x, y, z));
    let random = std::iter::repeat_with(|| numbers.vector()).take(ROUNDS);
    for v in special.into_iter().chain(random) {
        let g = glam::DVec3::from(v);
        let (got, want) = (v.try_normalize(), g.try_normalize());
        assert_eq!(got.is_some(), want.is_some(), "{v:?}");
        if let (Some(got), Some(want)) = (got, want) {
            assert_vector(got, want);
        }
        assert_vector(v.normalize_or_zero(), g.normalize_or_zero());
        seen.note(want.is_some());
    }
    seen.check();
    assert!(special[6].try_normalize().is_some() && special[7].try_normalize().is_some());
}

#[test]
fn matrix_products_match_glam_bit_for_bit() {
    let (mut numbers, mut seen) = (Numbers::new(3), Seen::default());
    for _ in 0..ROUNDS {
        let (a, b) = (DMat4(numbers.matrix64()), DMat4(numbers.matrix64()));
        let want = glam::DMat4::from(a) * glam::DMat4::from(b);
        assert_same64((a * b).0.as_flattened(), &want.to_cols_array());
        seen.note(want.is_finite());
    }
    seen.check();
}

#[test]
fn conversions_match_glam_bit_for_bit() {
    let (mut numbers, mut seen) = (Numbers::new(4), Seen::default());
    for _ in 0..ROUNDS {
        let v = numbers.array32();
        assert_vector(DVec3::from_f32(v), glam::Vec3::from(v).as_dvec3());
        let v = numbers.vector();
        let want = glam::DVec3::from(v).as_vec3().to_array();
        assert_same32(&v.to_f32(), &want);

        let m = numbers.matrix32();
        let (got, want) = (
            DMat4::from_f32(&m),
            glam::Mat4::from_cols_array_2d(&m).as_dmat4(),
        );
        assert_same64(got.0.as_flattened(), &want.to_cols_array());
        for (i, axis) in [want.x_axis, want.y_axis, want.z_axis]
            .into_iter()
            .enumerate()
        {
            assert_vector(got.axis(i), axis.truncate());
        }
        let m = DMat4(numbers.matrix64());
        let want = glam::DMat4::from(m).as_mat4();
        assert_same32(m.to_f32().as_flattened(), &want.to_cols_array());
        seen.note(want.is_finite());
    }
    seen.check();
}

/// Quy ước viết tay, không qua `glam`: cột trước hàng, và tích `a * b` áp `b` trước.
#[test]
fn matrices_are_column_major_and_apply_right_to_left() {
    let scale = DMat4([
        [2.0, 0.0, 0.0, 0.0],
        [0.0, 3.0, 0.0, 0.0],
        [0.0, 0.0, 4.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);
    let mut moved = scale;
    moved.0 = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [5.0, 6.0, 7.0, 1.0],
    ];
    assert_eq!((moved * scale).0[3], [5.0, 6.0, 7.0, 1.0]);
    assert_eq!((scale * moved).0[3], [10.0, 18.0, 28.0, 1.0]);
    assert_eq!((moved * scale).axis(1), DVec3::new(0.0, 3.0, 0.0));
    // Hệ tay phải: X × Y = Z.
    let (x, y) = (DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, 1.0, 0.0));
    assert_eq!(x.cross(y), DVec3::new(0.0, 0.0, 1.0));
}
