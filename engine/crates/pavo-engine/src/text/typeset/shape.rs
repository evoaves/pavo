//! Gọi `harfrust` cho một khúc chữ cùng font, cùng hệ chữ, cùng hướng, và lấy cụm còn thiếu từ font dự phòng.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use harfrust::{Direction, ShapePlan, ShapePlanKey, UnicodeBuffer};

use super::choose::{Chooser, Chosen, Link, form_of};
use super::{Line, Typesetter};
use crate::text::face::FaceId;
use crate::text::fonts::{Fonts, OpenFace};
use crate::text::glyph::GlyphFlags;
use crate::text::store::Store;
use crate::unicode::{Form, Script};

/// Số kế hoạch dàn của `harfrust` được nhớ.
const MAX_PLANS: usize = 16;
/// Font chỉ được sinh chừng này glyph cho mỗi ký tự, cộng thêm một phần cố định; quá mức đó thì coi như font không có chữ này.
const MAX_GLYPHS_PER_CHAR: usize = 64;
/// Số cặp dấu câu được nhớ (xem [`Shaper::joins`]).
const MAX_PAIRS: usize = 8192;

/// Một glyph, trước khi có vị trí. Các độ dài tính bằng em.
#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    /// Cụm của nó trong dòng cứng.
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) face: FaceId,
    pub(super) weight: u16,
    pub(super) id: u16,
    pub(super) flags: GlyphFlags,
    pub(super) advance: f32,
    pub(super) y_advance: f32,
    pub(super) x_offset: f32,
    pub(super) y_offset: f32,
    /// Phần trên và phần dưới đường cơ sở của font.
    pub(super) ascent: f32,
    pub(super) descent: f32,
    /// Cỡ (px vật lý), và có phải cỡ riêng của khoảng chữ hay không.
    pub(super) px: f32,
    pub(super) own_size: bool,
    pub(super) request: usize,
}

impl Glyph {
    pub(super) fn width(&self) -> f32 {
        self.px * self.advance
    }
}

/// Một khúc chữ cùng font và cùng hệ chữ.
pub(super) struct Run {
    pub(super) range: Range<usize>,
    /// Từ chứa nó: chữ Ả Rập nối với chữ ngay ngoài khúc.
    pub(super) word: Range<usize>,
    pub(super) script: Script,
    pub(super) rtl: bool,
}

#[derive(Default)]
pub(super) struct Shaper {
    buffer: Option<UnicodeBuffer>,
    plans: VecDeque<(FaceId, ShapePlan)>,
    /// Font có ghép hay đổi hình hai dấu câu này khi chúng đứng cạnh nhau không.
    pairs: HashMap<(FaceId, u16, char, char), bool>,
}

impl Shaper {
    pub(super) fn forget(&mut self) {
        self.plans.clear();
        self.pairs.clear();
    }

    /// Dàn `text` bằng `open`, rồi gọi `read` với từng glyph theo thứ tự hiển thị: `(mã, cụm, bước ngang, bước dọc, dời ngang, dời
    /// dọc)`, theo đơn vị của font. `false` khi font không dàn được.
    fn run(
        &mut self,
        open: &OpenFace,
        face: FaceId,
        (before, text, after): (&str, &str, &str),
        rtl: bool,
        mut read: impl FnMut(u32, usize, [i32; 4]),
    ) -> bool {
        let mut buffer = self.buffer.take().unwrap_or_default();
        if text.contains('\t') {
            buffer.push_str(&text.replace('\t', " "));
        } else {
            buffer.push_str(text);
        }
        buffer.set_pre_context(before);
        buffer.set_post_context(after);
        buffer.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        buffer.guess_segment_properties();
        let chars = buffer.len();
        let plans = &mut self.plans;
        let shaped = open.with_shaper(text, |shaper, instance| {
            let language = buffer.language();
            let key = ShapePlanKey::new(Some(buffer.script()), buffer.direction())
                .instance(Some(instance))
                .language(language.as_ref());
            let known = plans
                .iter()
                .position(|(of, plan)| *of == face && key.matches(plan));
            let at = known.unwrap_or_else(|| {
                let (direction, script) = (buffer.direction(), Some(buffer.script()));
                let plan = ShapePlan::new(shaper, direction, script, language.as_ref(), &[]);
                if plans.len() >= MAX_PLANS {
                    plans.pop_front();
                }
                plans.push_back((face, plan));
                plans.len() - 1
            });
            shaper.shape_with_plan(&plans[at].1, buffer, &[])
        });
        let Some(shaped) = shaped else {
            return false;
        };
        let fits = shaped.len() <= MAX_GLYPHS_PER_CHAR * (chars + 1);
        if fits {
            for (info, p) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                let lengths = [p.x_advance, p.y_advance, p.x_offset, p.y_offset];
                read(info.glyph_id, info.cluster as usize, lengths);
            }
            self.buffer = Some(shaped.clear());
        }
        fits
    }

    /// Dàn `run` bằng mặt font `chosen`, các glyph theo thứ tự chữ. Rỗng khi font không dùng được.
    fn glyphs(
        &mut self,
        fonts: &mut Fonts,
        line: &Line<'_>,
        run: &Run,
        chosen: Chosen,
    ) -> Option<Vec<Glyph>> {
        let open = fonts.open(chosen.face, chosen.weight)?;
        let metrics = open.metrics();
        if metrics.units_per_em == 0 {
            return None;
        }
        let scale = f32::from(metrics.units_per_em);
        let (ascent, descent) = (metrics.ascent / scale, -metrics.descent / scale);
        let mut flags = GlyphFlags::from_bits(0);
        if chosen.fake_italic {
            flags = flags.with(GlyphFlags::FAKE_ITALIC);
        }
        let text = (
            &line.text[run.word.start..run.range.start],
            &line.text[run.range.clone()],
            &line.text[run.range.end..run.word.end],
        );
        let mut glyphs: Vec<Glyph> = Vec::with_capacity(text.1.len());
        let fits = self.run(&open, chosen.face, text, run.rtl, |id, cluster, lengths| {
            let start = run.range.start + cluster;
            let look = line.look(start);
            let [advance, y_advance, x_offset, y_offset] = lengths.map(|v| v as f32 / scale);
            glyphs.push(Glyph {
                start,
                end: run.range.end,
                face: chosen.face,
                weight: chosen.weight,
                // Mã lớn hơn 16 bit không vẽ được: coi như thiếu.
                id: u16::try_from(id).unwrap_or(0),
                flags,
                advance,
                y_advance,
                x_offset,
                y_offset,
                ascent,
                descent,
                px: look.size.unwrap_or(line.source.size),
                own_size: look.size.is_some(),
                request: look.request,
            });
        });
        if !fits {
            return None;
        }
        if run.rtl {
            glyphs.reverse();
        }
        for i in (1..glyphs.len()).rev() {
            let (next_start, next_end) = (glyphs[i].start, glyphs[i].end);
            let same = glyphs[i - 1].start == next_start;
            glyphs[i - 1].end = if same { next_end } else { next_start };
        }
        Some(glyphs)
    }

    /// Mặt font `chosen` ghép hay đổi hình `a` và `b` khi chúng đứng cạnh nhau (như `->` của font lập trình): không xuống dòng
    /// giữa chúng.
    pub(super) fn joins(&mut self, fonts: &mut Fonts, chosen: Chosen, a: char, b: char) -> bool {
        let key = (chosen.face, chosen.weight, a, b);
        if let Some(joins) = self.pairs.get(&key) {
            return *joins;
        }
        let joins = fonts.open(chosen.face, chosen.weight).is_some_and(|open| {
            let mut ids = Vec::new();
            let text = String::from_iter([a, b]);
            self.run(&open, chosen.face, ("", &text, ""), false, |id, _, _| {
                ids.push(id)
            });
            let plain = [a, b].map(|c| open.glyph_of(c));
            ids.len() < 2 || (ids.len() == 2 && ids != plain)
        });
        if self.pairs.len() >= MAX_PAIRS {
            self.pairs.clear();
        }
        self.pairs.insert(key, joins);
        joins
    }
}

/// Các cụm trong `glyphs`, mỗi cụm là một khoảng chỉ số.
pub(super) fn clusters(glyphs: &[Glyph]) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut at = 0;
    glyphs
        .chunk_by(|a, b| a.start == b.start)
        .map(move |cluster| {
            at += cluster.len();
            at - cluster.len()..at
        })
}

fn lacks_glyph(glyphs: &[Glyph]) -> bool {
    glyphs.iter().any(|glyph| glyph.id == 0)
}

/// Thay các cụm `unfit` trong `glyphs` bằng cụm đủ glyph của `other`, kết quả dàn cùng khúc chữ với font khác. Hai font có thể chia
/// cụm khác nhau (chữ ghép): chỉ thay ở chỗ cả hai cùng bắt đầu và cùng kết thúc. Trả `true` nếu có thay.
fn replace(glyphs: &mut Vec<Glyph>, other: &[Glyph], unfit: impl Fn(&[Glyph]) -> bool) -> bool {
    let mut merged = Vec::with_capacity(glyphs.len());
    let mut replaced = false;
    let (mut ours, mut theirs) = (clusters(glyphs), clusters(other));
    while let Some(mut a) = ours.next() {
        let Some(mut b) = theirs.next() else {
            merged.extend_from_slice(&glyphs[a.start..]);
            break;
        };
        loop {
            let (a_end, b_end) = (glyphs[a.end - 1].end, other[b.end - 1].end);
            let next = match a_end.cmp(&b_end) {
                std::cmp::Ordering::Equal => break,
                std::cmp::Ordering::Less => ours.next().map(|next| a.end = next.end),
                std::cmp::Ordering::Greater => theirs.next().map(|next| b.end = next.end),
            };
            if next.is_none() {
                break;
            }
        }
        let take = unfit(&glyphs[a.clone()]) && !lacks_glyph(&other[b.clone()]);
        replaced |= take;
        merged.extend_from_slice(if take { &other[b] } else { &glyphs[a] });
    }
    drop(ours);
    *glyphs = merged;
    replaced
}

/// Cụm `glyphs` phải hiện ở dạng `form` mà font của nó cho dạng kia, hay không có nó.
fn lacks_form(store: &Store, text: &str, glyphs: &[Glyph], form: Form) -> bool {
    let (Some(first), Some(last)) = (glyphs.first(), glyphs.last()) else {
        return false;
    };
    Form::of(&text[first.start..last.end]) == Some(form)
        && (lacks_glyph(glyphs) || form_of(store, first.face) != form)
}

/// Chữ của các cụm mà [`lacks_form`] nói là sai dạng.
fn out_of_form<'a>(store: &Store, line: &Line<'a>, glyphs: &[Glyph], form: Form) -> Vec<&'a str> {
    clusters(glyphs)
        .map(|cluster| &glyphs[cluster])
        .filter(|cluster| lacks_form(store, line.text, cluster, form))
        .map(|cluster| &line.text[cluster[0].start..cluster[0].end])
        .collect()
}

/// Đổi các emoji trong `glyphs` sang font emoji, và các ký tự mà chữ xin ở dạng chữ sang font chữ, khi máy có font như vậy.
fn use_forms(
    (chooser, shaper): (&mut Chooser, &mut Shaper),
    fonts: &mut Fonts,
    line: &Line<'_>,
    run: &Run,
    listed: &[Link],
    glyphs: &mut Vec<Glyph>,
) {
    if Form::of(&line.text[run.range.clone()]).is_none() {
        return;
    }
    let look = line.look(run.range.start);
    for form in [Form::Emoji, Form::Text] {
        let mut left = out_of_form(&fonts.store, line, glyphs, form);
        if left.is_empty() {
            continue;
        }
        for link in chooser.in_form(&fonts.store, listed, &look.wanted, form) {
            let facts = fonts.facts(link.face);
            if !facts.is_some_and(|facts| left.iter().any(|text| facts.may_cover(text))) {
                continue;
            }
            let Some(chosen) = link.chosen(fonts, look) else {
                continue;
            };
            let Some(found) = shaper.glyphs(fonts, line, run, chosen) else {
                continue;
            };
            let store = &fonts.store;
            if replace(glyphs, &found, |cluster| {
                lacks_form(store, line.text, cluster, form)
            }) {
                left = out_of_form(store, line, glyphs, form);
            }
            if left.is_empty() {
                break;
            }
        }
    }
}

/// Dàn `run` và thêm glyph của nó vào `out`, theo thứ tự chữ.
pub(super) fn shape_run(
    typesetter: &mut Typesetter,
    fonts: &mut Fonts,
    line: &Line<'_>,
    run: &Run,
    out: &mut Vec<Glyph>,
) {
    let Typesetter { chooser, shaper } = typesetter;
    let look = line.look(run.range.start);
    let listed = chooser.listed(&fonts.store, look, run.script);
    let mut glyphs: Option<Vec<Glyph>> = None;
    // Các cụm còn thiếu, mỗi chuỗi một lần.
    let mut missing: Vec<&str> = Vec::new();
    // `None`: chưa cần tới mọi font.
    let mut everything = None;
    let mut next = 0;
    loop {
        let link = match listed.get(next) {
            Some(link) => *link,
            None => {
                let rest = everything
                    .get_or_insert_with(|| chooser.everything(&fonts.store, &look.wanted));
                match rest.get(next - listed.len()) {
                    Some(link) => *link,
                    None => break,
                }
            }
        };
        next += 1;
        if glyphs.is_some() {
            let facts = fonts.facts(link.face);
            if !facts.is_some_and(|facts| missing.iter().any(|text| facts.may_cover(text))) {
                continue;
            }
        }
        let Some(chosen) = link.chosen(fonts, look) else {
            continue;
        };
        let Some(found) = shaper.glyphs(fonts, line, run, chosen) else {
            continue;
        };
        let changed = match &mut glyphs {
            Some(glyphs) => replace(glyphs, &found, lacks_glyph),
            None => {
                let mut found = found;
                use_forms((chooser, shaper), fonts, line, run, &listed, &mut found);
                glyphs = Some(found);
                true
            }
        };
        if changed {
            let glyphs = glyphs.as_deref().unwrap_or_default();
            missing = missing_clusters(chooser, line, glyphs);
        }
        if missing.is_empty() {
            break;
        }
    }
    for cluster in missing {
        chooser.remember_lost(cluster);
    }
    out.extend(glyphs.unwrap_or_default());
}

/// Chữ của các cụm thiếu glyph mà còn đáng tìm ở font khác.
fn missing_clusters<'a>(chooser: &Chooser, line: &Line<'a>, glyphs: &[Glyph]) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    let missing = glyphs.iter().filter(|glyph| glyph.id == 0);
    missing
        .map(|glyph| &line.text[glyph.start..glyph.end])
        .filter(|text| !chooser.is_lost(text) && seen.insert(*text))
        .collect()
}
