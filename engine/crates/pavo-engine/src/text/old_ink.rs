//! Bộ tô cũ (`swash` và `zeno`), chỉ cho feature `legacy-text` và làm mốc so trong test (ADR 0034). Chỉ tệp này được nêu hai thư
//! viện đó.

use std::collections::HashMap;

use swash::scale::image::{Content, Image};
use swash::scale::{Render, ScaleContext, Scaler, Source, StrikeWith};
use swash::zeno::{self, Angle, Fill, Format, Mask, PathData, Transform, Vector};

use super::draw::offset;
use super::face::FaceId;
use super::fonts::OpenFace;
use super::glyph::{GlyphFlags, GlyphKey};
use super::outline::{Command, PixelBox, Point, Rule};
use super::raster::{GlyphBitmap, Raster};
use super::stroke::{Cap, Join, Stroke};

/// Bộ tô cũ đang được dùng. Trong test: chỉ bên trong [`with_old_ink`], vì ở đó cả hai bộ đều có.
pub(super) fn active() -> bool {
    #[cfg(test)]
    return switch::is_on();
    #[cfg(not(test))]
    true
}

#[cfg(test)]
pub(super) use switch::with_old_ink;

#[cfg(test)]
mod switch {
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn is_on() -> bool {
        ON.get()
    }

    /// Chạy `f` với bộ tô cũ.
    pub(in crate::text) fn with_old_ink<T>(f: impl FnOnce() -> T) -> T {
        ON.set(true);
        let result = f();
        ON.set(false);
        result
    }
}

/// Cách tách chuẩn tắc theo `swash`, mốc so của [`crate::unicode::decompose`].
#[cfg(test)]
pub(super) fn decomposed(c: char) -> Vec<char> {
    swash::text::Codepoint::decompose(c).collect()
}

/// Mọi ký tự được tách như `swash` tách, trừ ký tự có từ sau Unicode của nó.
#[cfg(test)]
#[test]
fn characters_are_decomposed_as_before() {
    let mut different = Vec::new();
    for c in '\0'..=char::MAX {
        if crate::unicode::decompose(c) != decomposed(c) {
            different.push(c);
        }
    }
    println!("{} khác: {different:?}", different.len());
    assert!(different.len() <= 40, "{}", different.len());
}

/// `swash` lấy được nét của `glyph` ở cỡ 32?
#[cfg(test)]
pub(super) fn draws(data: &[u8], glyph: u16, hint: bool) -> bool {
    let font = swash::FontRef::from_index(data, 0).unwrap();
    let mut context = ScaleContext::new();
    let mut scaler = context.builder(font).size(32.0).hint(hint).build();
    scaler.scale_outline(glyph).is_some()
}

#[derive(Default)]
pub(super) struct OldInk {
    /// Khoá của mặt font trong bộ nhớ đệm của `swash`, để mở lại font không tốn chỗ mới.
    known: HashMap<FaceId, swash::CacheKey>,
    scale: ScaleContext,
}

impl OldInk {
    /// Gọi `draw` với bộ tô của `swash` cho font, cỡ và độ đậm của `key`.
    fn scaled<T>(
        &mut self,
        open: &OpenFace,
        key: &GlyphKey,
        draw: impl FnOnce(&mut Scaler<'_>) -> Option<T>,
    ) -> Option<T> {
        let data = open.data();
        let found = swash::FontRef::from_index(&data, open.index() as usize)?;
        let font = swash::FontRef {
            key: *self.known.entry(key.font_id).or_insert(found.key),
            ..found
        };
        let weight = font
            .variations()
            .find_by_tag(swash::tag_from_bytes(b"wght"));
        let mut scaler = self
            .scale
            .builder(font)
            .size(f32::from_bits(key.font_size_bits))
            .hint(!key.flags.contains(GlyphFlags::DISABLE_HINTING));
        if let Some(axis) = weight {
            let value = f32::from(key.font_weight).max(axis.min_value());
            let setting = (axis.tag(), value.min(axis.max_value()));
            scaler = scaler.normalized_coords(font.variations().normalized_coords([setting]));
        }
        draw(&mut scaler.build())
    }

    pub(super) fn image(&mut self, open: &OpenFace, key: &GlyphKey) -> Raster {
        let offset = offset(key);
        let image = self.scaled(open, key, |scaler| {
            Render::new(&[
                Source::ColorOutline(0),
                Source::ColorBitmap(StrikeWith::BestFit),
                Source::Outline,
            ])
            .format(Format::Alpha)
            .offset(Vector::new(offset.x, offset.y))
            .transform(slant(key))
            .render(scaler, key.glyph_id)
        });
        let Some(Image {
            source,
            content,
            placement,
            mut data,
        }) = image
        else {
            return Raster::Empty;
        };
        if data.is_empty() {
            return Raster::Empty;
        }
        let area = PixelBox {
            left: placement.left,
            top: placement.top,
            width: placement.width,
            height: placement.height,
        };
        match content {
            Content::Mask => Raster::Mask(GlyphBitmap::new(area, data)),
            Content::Color => {
                // COLR v0 đã nhân alpha sẵn; ảnh bitmap thì chưa.
                if !matches!(source, Source::ColorOutline(_)) {
                    for p in data.as_chunks_mut::<4>().0 {
                        let a = u16::from(p[3]);
                        for c in &mut p[..3] {
                            *c = ((u16::from(*c) * a + 127) / 255) as u8;
                        }
                    }
                }
                Raster::Color(GlyphBitmap::new(area, data))
            }
            Content::SubpixelMask => Raster::Unsupported,
        }
    }

    pub(super) fn outline(&mut self, open: &OpenFace, key: &GlyphKey) -> Option<Vec<Command>> {
        self.scaled(open, key, |scaler| {
            let mut outline = scaler
                .scale_outline(key.glyph_id)
                .or_else(|| scaler.scale_color_outline(key.glyph_id))?;
            if let Some(slant) = slant(key) {
                outline.transform(&slant);
            }
            Some(outline.path().commands().map(from_zeno).collect())
        })
    }
}

/// Nghiêng giả 14°, khi `key` cần.
fn slant(key: &GlyphKey) -> Option<Transform> {
    let fake = key.flags.contains(GlyphFlags::FAKE_ITALIC);
    fake.then(|| Transform::skew(Angle::from_degrees(14.0), Angle::from_degrees(0.0)))
}

fn from_zeno(command: zeno::Command) -> Command {
    let p = |p: Vector| Point::new(p.x, p.y);
    match command {
        zeno::Command::MoveTo(a) => Command::MoveTo(p(a)),
        zeno::Command::LineTo(a) => Command::LineTo(p(a)),
        zeno::Command::QuadTo(a, b) => Command::QuadTo(p(a), p(b)),
        zeno::Command::CurveTo(a, b, c) => Command::CurveTo(p(a), p(b), p(c)),
        zeno::Command::Close => Command::Close,
    }
}

fn to_zeno(commands: &[Command]) -> Vec<zeno::Command> {
    let p = |p: Point| Vector::new(p.x, p.y);
    let convert = |command: &Command| match *command {
        Command::MoveTo(a) => zeno::Command::MoveTo(p(a)),
        Command::LineTo(a) => zeno::Command::LineTo(p(a)),
        Command::QuadTo(a, b) => zeno::Command::QuadTo(p(a), p(b)),
        Command::CurveTo(a, b, c) => zeno::Command::CurveTo(p(a), p(b), p(c)),
        Command::Close => zeno::Command::Close,
    };
    commands.iter().map(convert).collect()
}

/// Như [`super::coverage::cover`].
pub(super) fn cover(
    commands: &[Command],
    rule: Rule,
    corner: (i32, i32),
    (width, height): (usize, usize),
) -> Vec<u8> {
    let mut mask = vec![0; width * height];
    if !commands.is_empty() && !mask.is_empty() {
        Mask::new(&to_zeno(commands)[..])
            .style(match rule {
                Rule::NonZero => Fill::NonZero,
                Rule::EvenOdd => Fill::EvenOdd,
            })
            .size(width as u32, height as u32)
            .offset((-corner.0 as f32, -corner.1 as f32))
            .render_into(&mut mask, None);
    }
    mask
}

/// Như [`super::stroke::stroke`].
pub(super) fn stroke(path: &[Command], style: &Stroke, most: usize) -> Option<Vec<Command>> {
    let mut stroke = zeno::Stroke::new(style.width);
    stroke
        .cap(match style.cap {
            Cap::Butt => zeno::Cap::Butt,
            Cap::Round => zeno::Cap::Round,
            Cap::Square => zeno::Cap::Square,
        })
        .join(match style.join {
            Join::Miter => zeno::Join::Miter,
            Join::Round => zeno::Join::Round,
            Join::Bevel => zeno::Join::Bevel,
        })
        .miter_limit(style.miter_limit);
    let mut outline = Bounded {
        commands: Vec::new(),
        most,
        full: false,
    };
    zeno::apply(&to_zeno(path)[..], stroke, None, &mut outline);
    (!outline.full).then(|| outline.commands.into_iter().map(from_zeno).collect())
}

/// Nét viền đang được dựng. Quá `most` lệnh thì thôi giữ.
struct Bounded {
    commands: Vec<zeno::Command>,
    most: usize,
    full: bool,
}

impl Bounded {
    fn add(&mut self, command: zeno::Command) -> &mut Self {
        if self.commands.len() < self.most {
            self.commands.push(command);
        } else {
            self.full = true;
        }
        self
    }
}

impl zeno::PathBuilder for Bounded {
    fn current_point(&self) -> Vector {
        self.commands.current_point()
    }

    fn move_to(&mut self, to: impl Into<Vector>) -> &mut Self {
        self.add(zeno::Command::MoveTo(to.into()))
    }

    fn line_to(&mut self, to: impl Into<Vector>) -> &mut Self {
        self.add(zeno::Command::LineTo(to.into()))
    }

    fn quad_to(&mut self, control: impl Into<Vector>, to: impl Into<Vector>) -> &mut Self {
        self.add(zeno::Command::QuadTo(control.into(), to.into()))
    }

    fn curve_to(
        &mut self,
        control1: impl Into<Vector>,
        control2: impl Into<Vector>,
        to: impl Into<Vector>,
    ) -> &mut Self {
        self.add(zeno::Command::CurveTo(
            control1.into(),
            control2.into(),
            to.into(),
        ))
    }

    fn close(&mut self) -> &mut Self {
        self.add(zeno::Command::Close)
    }
}
