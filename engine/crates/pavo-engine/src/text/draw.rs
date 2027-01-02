//! Vẽ ảnh của một glyph từ font: nét đơn sắc, các lớp màu COLR v0, và ảnh có sẵn (`strikes.rs`).
//!
//! `skrifa` đọc nét và áp hinting; phần còn lại là của engine. Hộp ảnh được làm tròn như bản trước (ADR 0034), vì bố cục và
//! atlas dựa vào nó.

use std::sync::{Arc, Weak};

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{
    DrawSettings, HintingInstance, HintingMode, LcdLayout, OutlineGlyphCollection, OutlinePen,
};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use super::colr::{self, FOREGROUND_COLOR, Rgba};
use super::coverage::Canvas;
use super::face::FaceId;
use super::fonts::OpenFace;
use super::glyph::{GlyphFlags, GlyphKey};
use super::nesting::color_layers;
use super::outline::{Command, PixelBox, Point, Rule, bounds};
use super::raster::{GlyphBitmap, Raster};
use super::store::FontBytes;
use super::{color, strikes};

/// Cạnh lớn nhất của một ảnh mặt nạ (pixel), lớn hơn cạnh atlas. Font khai em quá nhỏ làm nét to hàng triệu pixel.
const MAX_SIDE: u32 = 4096;
/// Trần công tô của một glyph: số hàng và cột pixel mà nét đi qua, cộng số pixel của mọi lớp màu. Một glyph thật ở cỡ lớn nhất
/// cần chưa tới một phần mười.
const MAX_WORK: f32 = 67_108_864.0;
/// Số cỡ chữ của các font được nhớ kết quả dựng hinting.
const MAX_HINTS: usize = 16;

/// Hinting như bản trước: chỉ theo chiều dọc, không đổi bề rộng.
const HINTING: HintingMode = HintingMode::Smooth {
    lcd_subpixel: Some(LcdLayout::Horizontal),
    preserve_linear_metrics: true,
};

/// Hinting của một font ở một cỡ chữ và một độ đậm.
struct Hinted {
    face: (FaceId, u16, u32),
    /// Lần đọc tệp mà `instance` được dựng từ đó.
    file: Weak<FontBytes>,
    instance: HintingInstance,
    used: u64,
}

#[derive(Default)]
pub(super) struct Drawer {
    hinted: Vec<Hinted>,
    clock: u64,
    canvas: Canvas,
}

/// Lấy nét của glyph trong một font, ở một cỡ chữ.
struct Scaled<'a> {
    glyphs: OutlineGlyphCollection<'a>,
    settings: DrawSettingsOf<'a>,
    /// Độ nghiêng giả: x tăng thêm bao nhiêu mỗi đơn vị y.
    slant: f32,
}

enum DrawSettingsOf<'a> {
    Hinted(&'a HintingInstance),
    Plain(Size, LocationRef<'a>),
}

/// Độ nghiêng giả 14° khi `key` cần, không thì 0.
pub(super) fn slant(key: &GlyphKey) -> f32 {
    if key.flags.contains(GlyphFlags::FAKE_ITALIC) {
        14.0_f32.to_radians().tan()
    } else {
        0.0
    }
}

/// Phần lẻ của vị trí bút mà ảnh được dời theo, y hướng lên.
pub(super) fn offset(key: &GlyphKey) -> Point {
    let at = Point::new(key.x_bin.as_float(), key.y_bin.as_float());
    if key.flags.contains(GlyphFlags::PIXEL_FONT) {
        return Point::new(at.x.round(), at.y.round());
    }
    at
}

#[derive(Default)]
struct Commands(Vec<Command>);

impl OutlinePen for Commands {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Point::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Point::new(x, y)));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (c, p) = (Point::new(cx, cy), Point::new(x, y));
        self.0.push(Command::QuadTo(c, p));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b, p) = (Point::new(ax, ay), Point::new(bx, by), Point::new(x, y));
        self.0.push(Command::CurveTo(a, b, p));
    }
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

impl Scaled<'_> {
    /// `None` khi font không có nét của `glyph`, hay nét hỏng.
    fn outline(&self, glyph: u16) -> Option<Vec<Command>> {
        let glyph = self.glyphs.get(GlyphId::from(glyph))?;
        let settings = match self.settings {
            DrawSettingsOf::Hinted(instance) => DrawSettings::from(instance),
            DrawSettingsOf::Plain(size, location) => DrawSettings::unhinted(size, location),
        };
        let mut pen = Commands::default();
        glyph.draw(settings, &mut pen).ok()?;
        let mut commands = pen.0;
        if self.slant != 0.0 {
            let lean = |p: Point| Point::new(p.x + p.y * self.slant, p.y);
            for command in &mut commands {
                *command = command.map(lean);
            }
        }
        Some(commands)
    }
}

impl Drawer {
    fn hinting(
        &mut self,
        glyphs: &OutlineGlyphCollection<'_>,
        open: &OpenFace,
        key: &GlyphKey,
        size: Size,
    ) -> Option<usize> {
        glyphs.format()?;
        self.clock += 1;
        let (file, location) = (open.file(), open.location());
        let face = (key.font_id, key.font_weight, key.font_size_bits);
        let same = |hinted: &Hinted| {
            hinted.face == face && std::ptr::eq(hinted.file.as_ptr(), Arc::as_ptr(file))
        };
        let at = match self.hinted.iter().position(same) {
            Some(at) => at,
            None => {
                // Cùng chỗ cho font khác: `skrifa` dùng lại vùng nhớ.
                let oldest = (0..self.hinted.len()).min_by_key(|&i| self.hinted[i].used);
                let coords = location.coords();
                match oldest.filter(|_| self.hinted.len() >= MAX_HINTS) {
                    Some(at) => {
                        let mut hinted = self.hinted.swap_remove(at);
                        (hinted.instance)
                            .reconfigure(glyphs, size, coords, HINTING)
                            .ok()?;
                        (hinted.face, hinted.file) = (face, Arc::downgrade(file));
                        self.hinted.push(hinted);
                    }
                    None => self.hinted.push(Hinted {
                        face,
                        file: Arc::downgrade(file),
                        instance: HintingInstance::new(glyphs, size, coords, HINTING).ok()?,
                        used: 0,
                    }),
                }
                self.hinted.len() - 1
            }
        };
        self.hinted[at].used = self.clock;
        Some(at)
    }

    /// Chuẩn bị lấy nét của font `open` theo cỡ và hinting của `key`.
    fn scaled<'a>(
        &'a mut self,
        font: &FontRef<'a>,
        open: &'a OpenFace,
        key: &GlyphKey,
    ) -> (Scaled<'a>, &'a mut Canvas) {
        let px = f32::from_bits(key.font_size_bits);
        let size = if px > 0.0 {
            Size::new(px)
        } else {
            Size::unscaled()
        };
        let location = open.location();
        let glyphs = font.outline_glyphs();
        let hinted = if key.flags.contains(GlyphFlags::DISABLE_HINTING) {
            None
        } else {
            self.hinting(&glyphs, open, key, size)
        };
        let settings = match hinted {
            Some(at) => DrawSettingsOf::Hinted(&self.hinted[at].instance),
            None => DrawSettingsOf::Plain(size, location),
        };
        let scaled = Scaled {
            glyphs,
            settings,
            slant: slant(key),
        };
        (scaled, &mut self.canvas)
    }

    /// Ảnh của glyph `key`. `apple`: font là "Apple Color Emoji" (xem [`strikes::image`]).
    pub(super) fn image(&mut self, open: &OpenFace, key: &GlyphKey, apple: bool) -> Raster {
        let data = open.data();
        let Ok(font) = FontRef::from_index(&data, open.index()) else {
            return Raster::Empty;
        };
        let offset = offset(key);
        let (scaled, canvas) = self.scaled(&font, open, key);
        if let Some(layers) = layers(&font, open, &scaled, key.glyph_id) {
            return draw_layers(canvas, &layers, offset);
        }
        let px = f32::from_bits(key.font_size_bits);
        if let Some(raster) = strikes::image(&data, open.offset(), key.glyph_id, px, apple) {
            return raster;
        }
        match scaled.outline(key.glyph_id) {
            Some(commands) => draw_mask(canvas, &commands, offset),
            None => Raster::Empty,
        }
    }

    /// Nét của glyph `key`, chưa dời theo phần lẻ của vị trí bút; glyph chỉ có lớp màu thì là nét của mọi lớp.
    pub(super) fn outline(&mut self, open: &OpenFace, key: &GlyphKey) -> Option<Vec<Command>> {
        let data = open.data();
        let font = FontRef::from_index(&data, open.index()).ok()?;
        let (scaled, _) = self.scaled(&font, open, key);
        scaled.outline(key.glyph_id).or_else(|| {
            let layers = layers(&font, open, &scaled, key.glyph_id)?;
            Some(layers.into_iter().flat_map(|(path, _)| path).collect())
        })
    }
}

/// Nét và màu (alpha thẳng) của từng lớp COLR v0. `None` khi glyph không có lớp, hay có lớp không đọc được.
fn layers(
    font: &FontRef<'_>,
    open: &OpenFace,
    scaled: &Scaled<'_>,
    glyph: u16,
) -> Option<Vec<(Vec<Command>, Rgba)>> {
    let data = open.data();
    color::table(&data, open.offset(), b"CPAL")?;
    let layers = color_layers(&data, open.offset(), glyph)?;
    let palette = colr::palette(font);
    layers
        .map(|layer| {
            let (glyph, index) = layer?;
            let color = match index {
                colr::FOREGROUND => None,
                _ => palette.get(usize::from(index)).copied(),
            };
            Some((scaled.outline(glyph)?, color.unwrap_or(FOREGROUND_COLOR)))
        })
        .collect()
}

/// Số hàng và cột pixel mà các đoạn nối mọi điểm của hình đi qua, không ít hơn số chính nét đi qua.
fn travel(commands: &[Command]) -> f32 {
    let (mut start, mut at, mut total) = (Point::ZERO, Point::ZERO, 0.0);
    for command in commands {
        if let Command::MoveTo(p) = command {
            (start, at) = (*p, *p);
        }
        let to_start = matches!(command, Command::Close).then_some(start);
        for p in command.points().chain(to_start) {
            total += 1.0 + (p.x - at.x).abs() + (p.y - at.y).abs();
            at = p;
        }
    }
    total
}

/// Hộp vẽ được: cạnh không quá `side`, và công tô `work` không quá trần. Viết theo chiều này để `NaN` cũng bị từ chối.
fn fits(area: &PixelBox, side: u32, work: f32) -> bool {
    area.width.max(area.height) <= side && work <= MAX_WORK
}

fn draw_mask(canvas: &mut Canvas, commands: &[Command], offset: Point) -> Raster {
    let area = PixelBox::of_mask(commands, offset);
    if !fits(&area, MAX_SIDE, travel(commands)) {
        return Raster::Unsupported;
    }
    let data = cover(canvas, commands, offset, &area);
    if data.is_empty() {
        return Raster::Empty;
    }
    Raster::Mask(GlyphBitmap::new(area, data))
}

/// Độ phủ của nét (y hướng lên) trên các pixel của `area`.
fn cover(canvas: &mut Canvas, commands: &[Command], offset: Point, area: &PixelBox) -> Vec<u8> {
    let size = (area.width as usize, area.height as usize);
    let (left, top) = (area.left as f32, area.top as f32);
    canvas.cover(commands, Rule::NonZero, size, |p| {
        Point::new(p.x + offset.x - left, top - (p.y + offset.y))
    })
}

/// Chồng các lớp màu lên nhau.
fn draw_layers(canvas: &mut Canvas, layers: &[(Vec<Command>, Rgba)], offset: Point) -> Raster {
    let (min, max) = bounds(layers.iter().flat_map(|(path, _)| path));
    // Bản trước làm tròn hộp của glyph nhiều lớp khác với hộp mặt nạ, và có thể cắt mất một hàng mờ ở mép.
    let (width, height) = ((max.x - min.x).ceil() as u32, (max.y - min.y).ceil() as u32);
    let area = PixelBox {
        left: (min.x + offset.x).floor() as i32,
        top: ((min.y + offset.y).ceil() as i32).saturating_add_unsigned(height),
        width,
        height,
    };
    let pixels = width as f32 * height as f32;
    let work = layers.iter().map(|(path, _)| pixels + travel(path)).sum();
    if !fits(&area, colr::MAX_SIDE.cast_unsigned(), work) {
        return Raster::Unsupported;
    }
    let mut image = vec![[0.0_f32; 4]; area.width as usize * area.height as usize];
    for (path, color) in layers {
        let mask = cover(canvas, path, offset, &area);
        let [r, g, b, alpha] = *color;
        for (pixel, covered) in image.iter_mut().zip(mask) {
            if covered == 0 {
                continue;
            }
            if covered == 255 && alpha == 1.0 {
                *pixel = [r, g, b, 1.0];
                continue;
            }
            let alpha = alpha * f32::from(covered) / 255.0;
            let below = 1.0 - alpha;
            for (channel, color) in pixel.iter_mut().zip([r, g, b, 1.0]) {
                *channel = color * alpha + *channel * below;
            }
        }
    }
    Raster::Color(GlyphBitmap::new(area, to_bytes(&image)))
}

/// Ảnh RGBA8 từ màu đã nhân alpha, mỗi kênh 0..=1.
pub(super) fn to_bytes(image: &[Rgba]) -> Vec<u8> {
    // Cộng nửa rồi cắt: `f32::round` là một lời gọi hàm trên x86-64 cơ bản.
    let byte = |c: f32| (c * 255.0 + 0.5) as u8;
    let bytes = |&[r, g, b, a]: &Rgba| {
        let a = a.clamp(0.0, 1.0);
        // Sai số `f32` không được làm kênh màu vượt alpha.
        let [r, g, b] = [r, g, b].map(|c| byte(c.clamp(0.0, a)));
        [r, g, b, byte(a)]
    };
    let mut out = vec![0; image.len() * 4];
    for (out, pixel) in out.as_chunks_mut::<4>().0.iter_mut().zip(image) {
        *out = bytes(pixel);
    }
    out
}

#[cfg(test)]
mod tests;
