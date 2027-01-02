//! Chọn font cho một khúc chữ.
//!
//! Thứ tự: mặt font đã xin; mặt thường của chính họ đó; danh sách của app; với chữ đơn cách, các font đơn cách của máy; danh sách
//! của hệ điều hành cho hệ chữ đó, rồi cho mọi hệ chữ; cuối cùng là mọi font. Độ đậm và kiểu nghiêng được xét ngay ở đây: mỗi họ
//! cho mặt font gần nhất với kiểu đã xin, rồi mặt thường của nó. Vì vậy chữ đậm dùng đúng các họ mà chữ thường dùng.
//!
//! Nhiều font chữ có sẵn hình đen trắng của emoji (DejaVu Sans, Menlo). Ký tự phải hiện như emoji vì vậy tìm ở font emoji trước, và
//! ký tự phải hiện như chữ thì tìm ở font chữ trước ([`Chooser::in_form`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::platform::{common_families, is_placeholder, script_families};
use crate::text::FontStyle;
use crate::text::face::{Face, FaceId, FaceWidth, Family};
use crate::text::font::FaceAttrs;
use crate::text::fonts::Fonts;
use crate::text::laid::Look;
use crate::text::store::{Os, Store};
use crate::unicode::{Form, Script};

/// Số danh sách ứng viên được nhớ.
const MAX_CHAINS: usize = 1024;
/// Số cụm mà không font nào có được nhớ.
const MAX_LOST: usize = 4096;

/// Một mặt font để thử, theo thứ tự.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Link {
    pub(super) face: FaceId,
    pub(super) role: Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Mặt font đã xin: độ đậm đã tính sẵn.
    Asked,
    /// Gần nhất với kiểu đã xin: theo độ đậm đã xin nếu có trục, và nghiêng giả nếu cần.
    Near,
    /// Mặt thường, dùng nguyên như nó có.
    Plain,
}

/// Mặt font cùng độ đậm và độ nghiêng giả để dàn và tô.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chosen {
    pub(super) face: FaceId,
    pub(super) weight: u16,
    pub(super) fake_italic: bool,
}

/// `face` xa kiểu đã xin bao nhiêu, nhỏ hơn là gần hơn: độ đậm, rồi độ giãn, rồi kiểu nghiêng.
fn away(face: &Face<'_>, wanted: &FaceAttrs) -> (u16, u16, u8, u16, FaceWidth) {
    let style = match (wanted.style, face.style) {
        (wanted, style) if wanted == style => 0,
        (FontStyle::Normal, _) | (_, FontStyle::Normal) => 2,
        _ => 1,
    };
    (
        face.weight.abs_diff(wanted.weight),
        face.width.0.abs_diff(wanted.width.0),
        style,
        face.weight,
        face.width,
    )
}

fn is_emoji(store: &Store, face: FaceId) -> bool {
    let info = store.info(face);
    info.is_some_and(|info| info.post_script_name.contains("Emoji"))
}

fn is_colour(store: &Store, face: FaceId) -> bool {
    store.info(face).is_some_and(|info| info.colour)
}

/// Dạng của ký tự trong mặt font này: font emoji và font màu cho emoji, font khác cho chữ.
pub(super) fn form_of(store: &Store, face: FaceId) -> Form {
    if is_emoji(store, face) || is_colour(store, face) {
        Form::Emoji
    } else {
        Form::Text
    }
}

/// `faces` theo thứ tự mà chữ thường dùng chúng, font emoji trước. Chữ đậm hay nghiêng theo cùng thứ tự họ: mỗi họ cho mặt gần
/// nhất với `wanted`, rồi mặt mà chữ thường dùng.
fn by_family<'a>(
    store: &Store,
    faces: impl Iterator<Item = Face<'a>>,
    wanted: &FaceAttrs,
) -> Vec<Link> {
    let plain = FaceAttrs::of(None, None);
    let mut faces: Vec<_> = faces
        .map(|face| (!is_emoji(store, face.id), away(&face, &plain), face.id))
        .collect();
    faces.sort_unstable();
    let faces = faces.into_iter().map(|(.., face)| face);
    let near = |face| Link {
        face,
        role: Role::Near,
    };
    if kind(wanted) == kind(&plain) {
        return faces.map(near).collect();
    }
    let usable: HashSet<FaceId> = faces.clone().collect();
    let mut seen = HashSet::new();
    let mut links = Vec::with_capacity(usable.len());
    for face in faces {
        let family = store.face(face).and_then(|face| face.family());
        let closest = family.and_then(|name| store.query(Family::Name(name), wanted));
        for link in [
            closest.filter(|face| usable.contains(face)).map(near),
            Some(Link {
                face,
                role: Role::Plain,
            }),
        ] {
            links.extend(link.filter(|link| seen.insert(link.face)));
        }
    }
    links
}

type Kind = (u16, FontStyle, FaceWidth);

fn kind(face: &FaceAttrs) -> Kind {
    (face.weight, face.style, face.width)
}

#[derive(PartialEq, Eq, Hash)]
struct ChainKey {
    asked: Option<FaceId>,
    wanted: Kind,
    monospace: bool,
    script: Script,
}

pub(super) struct Chooser {
    os: Os,
    locale: String,
    pub(super) app_families: Vec<&'static str>,
    /// Ứng viên có tên trong một danh sách.
    chains: HashMap<ChainKey, Arc<[Link]>>,
    /// Mọi mặt font, theo kiểu đã xin: chỉ dựng khi danh sách kia không đủ.
    everything: HashMap<Kind, Arc<[Link]>>,
    /// Mọi mặt font cho emoji, theo kiểu đã xin.
    emoji: HashMap<Kind, Arc<[Link]>>,
    lost: HashSet<Box<str>>,
}

impl Chooser {
    pub(super) fn new(locale: String) -> Self {
        Self {
            os: Os::current(),
            locale,
            app_families: Vec::new(),
            chains: HashMap::new(),
            everything: HashMap::new(),
            emoji: HashMap::new(),
            lost: HashSet::new(),
        }
    }

    pub(super) fn forget(&mut self) {
        self.chains.clear();
        self.everything.clear();
        self.emoji.clear();
        self.lost.clear();
    }

    /// Không font nào có `cluster`, theo lần dò trước.
    pub(super) fn is_lost(&self, cluster: &str) -> bool {
        self.lost.contains(cluster)
    }

    pub(super) fn remember_lost(&mut self, cluster: &str) {
        if self.lost.len() >= MAX_LOST {
            self.lost.clear();
        }
        self.lost.insert(cluster.into());
    }

    /// Ứng viên cho chữ `script` kiểu `look`, không kể [`Self::everything`].
    pub(super) fn listed(&mut self, store: &Store, look: &Look<'_>, script: Script) -> Arc<[Link]> {
        let key = ChainKey {
            asked: look.face.face,
            wanted: kind(&look.wanted),
            monospace: look.family == Family::Monospace,
            script,
        };
        if let Some(chain) = self.chains.get(&key) {
            return chain.clone();
        }
        let mut links: Vec<Link> = Vec::new();
        let mut add = |face: Option<FaceId>, role| {
            if let Some(face) = face
                && !links.iter().any(|link| link.face == face)
            {
                links.push(Link { face, role });
            }
        };
        let plain = FaceAttrs::of(None, None);
        add(look.face.face, Role::Asked);
        if let Some(own) = look.face.face.and_then(|id| store.face(id)?.family()) {
            add(store.query(Family::Name(own), &plain), Role::Plain);
        }
        let mut add_families = |families: &[&str]| {
            for family in families {
                add(store.query(Family::Name(family), &look.wanted), Role::Near);
                add(store.query(Family::Name(family), &plain), Role::Plain);
            }
        };
        add_families(&self.app_families);
        let mut monospaced = Vec::new();
        if key.monospace {
            let faces = store.faces().filter(|face| {
                face.monospaced && store.is_system(face.id) && !is_emoji(store, face.id)
            });
            monospaced = by_family(store, faces, &look.wanted);
        }
        let listed = script_families(self.os, script, &self.locale);
        if monospaced.is_empty() {
            add_families(listed);
            add_families(common_families(self.os));
        } else {
            for Link { face, role } in monospaced {
                add(Some(face), role);
            }
            for family in listed.iter().chain(common_families(self.os)) {
                add(store.query(Family::Name(family), &look.wanted), Role::Near);
                add(store.query(Family::Name(family), &plain), Role::Plain);
            }
        }
        if self.chains.len() >= MAX_CHAINS {
            self.chains.clear();
        }
        let chain: Arc<[Link]> = links.into();
        self.chains.insert(key, chain.clone());
        chain
    }

    /// Ứng viên cho các ký tự phải hiện ở dạng `form`: những font của `listed` cho dạng đó, rồi với emoji thì mọi font emoji của
    /// máy, font màu trước.
    pub(super) fn in_form(
        &mut self,
        store: &Store,
        listed: &[Link],
        wanted: &FaceAttrs,
        form: Form,
    ) -> Vec<Link> {
        let fits = |link: &Link| form_of(store, link.face) == form;
        let mut links: Vec<Link> = listed.iter().copied().filter(fits).collect();
        if form == Form::Emoji {
            if self.emoji.len() >= MAX_CHAINS {
                self.emoji.clear();
            }
            let os = self.os;
            let all = self.emoji.entry(kind(wanted)).or_insert_with(|| {
                let faces = store.faces().filter(|face| {
                    form_of(store, face.id) == Form::Emoji
                        && !(face.families()).any(|name| is_placeholder(os, name))
                });
                let mut all = by_family(store, faces, wanted);
                all.sort_by_key(|link| !is_colour(store, link.face));
                all.into()
            });
            links.extend_from_slice(all);
        }
        links
    }

    /// Mọi mặt font cho chữ kiểu `wanted`; font emoji đứng đầu.
    pub(super) fn everything(&mut self, store: &Store, wanted: &FaceAttrs) -> Arc<[Link]> {
        let key = kind(wanted);
        if let Some(links) = self.everything.get(&key) {
            return links.clone();
        }
        let faces = store
            .faces()
            .filter(|face| !(face.families()).any(|name| is_placeholder(self.os, name)));
        let links = by_family(store, faces, wanted);
        if self.everything.len() >= MAX_CHAINS {
            self.everything.clear();
        }
        let links: Arc<[Link]> = links.into();
        self.everything.insert(key, links.clone());
        links
    }
}

impl Link {
    /// Độ đậm và độ nghiêng giả để dùng mặt font này cho chữ kiểu `look`.
    pub(super) fn chosen(self, fonts: &Fonts, look: &Look<'_>) -> Option<Chosen> {
        let info = fonts.store.info(self.face)?;
        let upright = info.style == FontStyle::Normal;
        let (weight, fake_italic) = match self.role {
            Role::Asked => (
                look.face.weight,
                upright && look.face.style != FontStyle::Normal,
            ),
            Role::Near => {
                let axis = fonts.facts(self.face)?.on_weight_axis(look.wanted.weight);
                (
                    axis.unwrap_or(info.weight),
                    upright && look.wanted.style != FontStyle::Normal,
                )
            }
            Role::Plain => (info.weight, false),
        };
        Some(Chosen {
            face: self.face,
            weight,
            fake_italic,
        })
    }
}
