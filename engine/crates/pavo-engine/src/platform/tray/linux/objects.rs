//! Các đối tượng mà desktop gọi tới: icon, menu, và ba giao diện chuẩn của D-Bus (ADR 0024 QĐ-2).

use std::collections::HashSet;

use super::super::Item;
use super::super::TrayEvent;
use super::super::rules::{NumberedMenu, argb, menu_label};
use super::wire::{Invalid, MAX_SENT, Message, Outgoing, Writer, is_interface};
use super::{Face, State};

pub(super) const ITEM_PATH: &str = "/StatusNotifierItem";
pub(super) const ITEM: &str = "org.kde.StatusNotifierItem";
pub(super) const MENU_PATH: &str = "/MenuBar";
pub(super) const MENU: &str = "com.canonical.dbusmenu";
pub(super) const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
const PEER: &str = "org.freedesktop.DBus.Peer";

/// Token Wayland dài nhất được giữ. Token thật chỉ vài chục byte.
const MAX_TOKEN: usize = 4096;

/// Câu trả lời lỗi: tên lỗi chuẩn, và lời.
#[derive(Debug)]
pub(super) struct Failure(&'static str, String);

impl Failure {
    pub(super) fn too_large() -> Self {
        let text = "the message is too large".into();
        Self("org.freedesktop.DBus.Error.LimitsExceeded", text)
    }

    fn unknown_item() -> Self {
        Self::invalid("no such menu item")
    }

    fn invalid(text: &str) -> Self {
        Self("org.freedesktop.DBus.Error.InvalidArgs", text.into())
    }

    fn unknown_method(member: &str) -> Self {
        let text = format!("Unknown method '{member}'");
        Self("org.freedesktop.DBus.Error.UnknownMethod", text)
    }

    fn unknown_interface(interface: &str) -> Self {
        let text = format!("Unknown interface '{interface}'");
        Self("org.freedesktop.DBus.Error.UnknownInterface", text)
    }

    fn unknown_property(property: &str) -> Self {
        let text = format!("Unknown property '{property}'");
        Self("org.freedesktop.DBus.Error.UnknownProperty", text)
    }

    pub(super) fn reply<'a>(&self, call: &'a Message) -> Outgoing<'a> {
        Outgoing::error(call, self.0, &self.1)
    }
}

impl From<Invalid> for Failure {
    fn from(Invalid(problem): Invalid) -> Self {
        Self::invalid(problem)
    }
}

/// Chữ ký và thân của câu trả lời.
type Answer = Result<(&'static str, Writer), Failure>;

fn values(signature: &'static str, write: impl FnOnce(&mut Writer)) -> Answer {
    let mut body = Writer::default();
    write(&mut body);
    Ok((signature, body))
}

fn nothing() -> Answer {
    values("", |_| {})
}

/// Các đường dẫn có đối tượng. Gốc chỉ có ba giao diện chuẩn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Object {
    Root,
    Item,
    Menu,
}

impl Object {
    fn at(path: &str) -> Option<Self> {
        match path {
            "/" => Some(Self::Root),
            ITEM_PATH => Some(Self::Item),
            MENU_PATH => Some(Self::Menu),
            _ => None,
        }
    }

    /// Giao diện riêng của đối tượng.
    fn own(self) -> Option<&'static str> {
        match self {
            Self::Root => None,
            Self::Item => Some(ITEM),
            Self::Menu => Some(MENU),
        }
    }
}

/// Làm việc mà lời gọi đòi, và trả câu trả lời của nó.
pub(super) fn answer(face: &Face, call: &Message) -> Answer {
    let path = call.path.as_deref().unwrap_or_default();
    let member = call.member.as_deref().unwrap_or_default();
    let Some(interface) = call.interface.as_deref() else {
        let text = "Missing interface".into();
        return Err(Failure("org.freedesktop.DBus.Error.Failed", text));
    };
    // `Peer` trả lời ở mọi đường dẫn, kể cả nơi không có gì.
    if interface == PEER {
        return peer(member);
    }
    let object = Object::at(path).ok_or_else(|| {
        let text = format!("Unknown object '{path}'");
        Failure("org.freedesktop.DBus.Error.UnknownObject", text)
    })?;
    match interface {
        INTROSPECTABLE if member == "Introspect" => {
            values("s", |body| body.str(&introspection(object)))
        }
        INTROSPECTABLE => Err(Failure::unknown_method(member)),
        PROPERTIES => properties(face, object, member, call),
        ITEM if object == Object::Item => item(face, member, call),
        MENU if object == Object::Menu => menu(face, member, call),
        _ => Err(Failure::unknown_interface(interface)),
    }
}

fn peer(member: &str) -> Answer {
    match member {
        "Ping" => nothing(),
        "GetMachineId" => {
            let id = std::fs::read_to_string("/var/lib/dbus/machine-id")
                .or_else(|_| std::fs::read_to_string("/etc/machine-id"));
            match id {
                Ok(id) => values("s", |body| body.str(id.trim_end())),
                Err(error) => Err(Failure(
                    "org.freedesktop.DBus.Error.Failed",
                    format!("the machine has no id: {error}"),
                )),
            }
        }
        _ => Err(Failure::unknown_method(member)),
    }
}

/// Không thuộc tính nào ghi được: `Set` luôn là lỗi, với cùng tên lỗi như `zbus`.
fn properties(face: &Face, object: Object, member: &str, call: &Message) -> Answer {
    let (interface, property) = match member {
        "Get" => call.arguments("ss", |body| Ok((body.str()?, Some(body.str()?))))?,
        "GetAll" => (call.arguments("s", |body| body.str())?, None),
        "Set" => call.arguments("ssv", |body| {
            let names = (body.str()?, Some(body.str()?));
            body.skip_variant(0)?;
            Ok(names)
        })?,
        _ => return Err(Failure::unknown_method(member)),
    };
    if !is_interface(interface) {
        return Err(Failure::invalid("invalid interface name"));
    }
    let own = object.own() == Some(interface);
    if !own && ![PEER, INTROSPECTABLE, PROPERTIES].contains(&interface) {
        return Err(Failure::unknown_interface(interface));
    }
    let names: &[&str] = match object {
        Object::Item if own => &ITEM_PROPERTIES,
        Object::Menu if own => &MENU_PROPERTIES,
        _ => &[],
    };
    let state = face.lock();
    let write = |name: &str, body: &mut Writer| match object {
        Object::Menu => menu_property(name, body),
        _ => item_property(&state, name, body),
    };
    let Some(property) = property else {
        return values("a{sv}", |body| {
            body.array(8, |body| {
                for name in names {
                    body.structure();
                    body.str(name);
                    write(name, body);
                }
            });
        });
    };
    if member == "Set" || !names.contains(&property) {
        return Err(Failure::unknown_property(property));
    }
    values("v", |body| write(property, body))
}

const ITEM_PROPERTIES: [&str; 16] = [
    "AttentionIconName",
    "AttentionIconPixmap",
    "AttentionMovieName",
    "Category",
    "IconName",
    "IconPixmap",
    "IconThemePath",
    "Id",
    "ItemIsMenu",
    "Menu",
    "OverlayIconName",
    "OverlayIconPixmap",
    "Status",
    "Title",
    "ToolTip",
    "WindowId",
];

const MENU_PROPERTIES: [&str; 4] = ["IconThemePath", "Status", "TextDirection", "Version"];

fn text(body: &mut Writer, text: &str) {
    body.signature("s");
    body.str(text);
}

/// Giá trị (variant) của một thuộc tính trong [`ITEM_PROPERTIES`].
fn item_property(state: &State, name: &str, body: &mut Writer) {
    match name {
        "Category" => text(body, "ApplicationStatus"),
        "Id" | "Title" => text(body, &state.id),
        "Status" => text(body, "Active"),
        "WindowId" => {
            body.signature("i");
            body.i32(0);
        }
        "Menu" => {
            body.signature("o");
            body.str(MENU_PATH);
        }
        // Bấm trái là `Activate`, không phải mở menu.
        "ItemIsMenu" => {
            body.signature("b");
            body.bool(false);
        }
        // Ảnh như giao thức đòi: rộng, cao, điểm ảnh ARGB. Cạnh đã kiểm là từ 16 đến 256.
        "IconPixmap" => {
            body.signature("a(iiay)");
            body.array(8, |body| {
                body.structure();
                body.u32(state.icon.width());
                body.u32(state.icon.height());
                body.bytes(&argb(state.icon.rgba()));
            });
        }
        "OverlayIconPixmap" | "AttentionIconPixmap" => {
            body.signature("a(iiay)");
            body.array(8, |_| {});
        }
        // Tên icon, ảnh, tiêu đề, mô tả. Chữ nằm ở tiêu đề, không ở mô tả: chỗ đó đọc thẻ HTML.
        "ToolTip" => {
            body.signature("(sa(iiay)ss)");
            body.structure();
            body.str("");
            body.array(8, |_| {});
            body.str(&state.tooltip);
            body.str("");
        }
        // Không có tên icon nào.
        _ => text(body, ""),
    }
}

/// Giá trị (variant) của một thuộc tính trong [`MENU_PROPERTIES`].
fn menu_property(name: &str, body: &mut Writer) {
    match name {
        "Version" => {
            body.signature("u");
            body.u32(3);
        }
        "IconThemePath" => {
            body.signature("as");
            body.strings(&[]);
        }
        "Status" => text(body, "normal"),
        _ => text(body, "ltr"),
    }
}

fn item(face: &Face, member: &str, call: &Message) -> Answer {
    match member {
        "Activate" => {
            call.arguments("ii", |body| Ok((body.i32()?, body.i32()?)))?;
            face.click(Some(TrayEvent::Activated {
                activation_token: None,
            }));
        }
        "ProvideXdgActivationToken" => {
            let token = call.arguments("s", |body| body.str())?;
            if token.len() > MAX_TOKEN {
                return Err(Failure::too_large());
            }
            face.give_token(token.to_owned());
        }
        _ => return Err(Failure::unknown_method(member)),
    }
    nothing()
}

enum Value {
    Text(String),
    Bool(bool),
    Number(i32),
}

impl Value {
    fn write(&self, body: &mut Writer) {
        match self {
            Self::Text(own) => text(body, own),
            Self::Bool(value) => {
                body.signature("b");
                body.bool(*value);
            }
            Self::Number(value) => {
                body.signature("i");
                body.i32(*value);
            }
        }
    }
}

/// Thuộc tính của mục số `number`. Thiếu nghĩa là giá trị mặc định của giao thức. `None`: không có mục đó.
fn row(menu: &NumberedMenu, number: i32) -> Option<Vec<(&'static str, Value)>> {
    let word = |name, value: &str| (name, Value::Text(value.into()));
    if number == 0 {
        return Some(vec![word("children-display", "submenu")]);
    }
    let label = |text: &str| ("label", Value::Text(menu_label(text, '_')));
    Some(match menu.item(number)? {
        Item::Action { label: text, .. } => vec![label(text)],
        Item::Check {
            label: text,
            checked,
            ..
        } => vec![
            label(text),
            word("toggle-type", "checkmark"),
            ("toggle-state", Value::Number((*checked).into())),
        ],
        Item::Disabled { label: text } => vec![label(text), ("enabled", Value::Bool(false))],
        Item::Separator => vec![word("type", "separator")],
    })
}

/// Tên thuộc tính mà desktop hỏi; rỗng là tất cả.
type Names<'a> = HashSet<&'a str>;

/// Ghi thuộc tính của một mục (`a{sv}`), chỉ những tên trong `names`.
fn write_row(row: &[(&'static str, Value)], names: &Names<'_>, body: &mut Writer) {
    body.array(8, |body| {
        for (name, value) in row {
            if names.is_empty() || names.contains(name) {
                body.structure();
                body.str(name);
                value.write(body);
            }
        }
    });
}

/// Thân của tín hiệu `ItemsPropertiesUpdated`: mọi thuộc tính của các mục đã đổi, không thuộc tính nào bị bỏ.
pub(super) fn updated_items(menu: &NumberedMenu, numbers: &[i32], body: &mut Writer) {
    body.array(8, |body| {
        for number in numbers {
            if let Some(row) = row(menu, *number) {
                body.structure();
                body.i32(*number);
                write_row(&row, &Names::new(), body);
            }
        }
    });
    body.array(8, |_| {});
}

/// Menu: một gốc (số 0) và một tầng mục.
fn menu(face: &Face, member: &str, call: &Message) -> Answer {
    match member {
        "GetLayout" => {
            let (parent, depth, names) = call.arguments("iias", |body| {
                Ok((body.i32()?, body.i32()?, body.array(4, |body| body.str())?))
            })?;
            layout(&face.lock(), parent, depth, &names.into_iter().collect())
        }
        "GetGroupProperties" => {
            let (numbers, names) = call.arguments("aias", |body| {
                Ok((
                    body.array(4, |body| body.i32())?,
                    body.array(4, |body| body.str())?,
                ))
            })?;
            group(&face.lock(), numbers, &names.into_iter().collect())
        }
        "GetProperty" => {
            let (number, name) = call.arguments("is", |body| Ok((body.i32()?, body.str()?)))?;
            let row = row(&face.lock().menu, number).ok_or_else(Failure::unknown_item)?;
            let found = row.iter().find(|(own, _)| *own == name);
            let (_, value) =
                found.ok_or_else(|| Failure::invalid("the property has its default value"))?;
            values("v", |body| value.write(body))
        }
        "Event" => {
            let (number, event) = call.arguments("isvu", event)?;
            if handle(face, number, event) {
                nothing()
            } else {
                Err(Failure::unknown_item())
            }
        }
        // Trả các số không có trong menu; không số nào có thì là lỗi, như giao thức đòi.
        "EventGroup" => {
            let events = call.arguments("a(isvu)", |body| {
                body.array(8, |body| {
                    body.structure()?;
                    event(body)
                })
            })?;
            let mut unknown = Vec::new();
            for (number, event) in &events {
                if !handle(face, *number, event) {
                    unknown.push(*number);
                }
            }
            if !events.is_empty() && unknown.len() == events.len() {
                return Err(Failure::unknown_item());
            }
            values("ai", |body| write_numbers(&unknown, body))
        }
        // Luôn `false`: menu đổi thì đã có tín hiệu.
        "AboutToShow" => {
            let number = call.arguments("i", |body| body.i32())?;
            if !has(face, number) {
                return Err(Failure::unknown_item());
            }
            values("b", |body| body.bool(false))
        }
        "AboutToShowGroup" => {
            let mut unknown = call.arguments("ai", |body| body.array(4, |body| body.i32()))?;
            let count = unknown.len();
            unknown.retain(|number| !has(face, *number));
            if count > 0 && unknown.len() == count {
                return Err(Failure::unknown_item());
            }
            values("aiai", |body| {
                write_numbers(&[], body);
                write_numbers(&unknown, body);
            })
        }
        _ => Err(Failure::unknown_method(member)),
    }
}

/// Một sự kiện của menu: mã số, tên, dữ liệu (chỉ kiểm), lúc xảy ra.
fn event<'a>(body: &mut super::wire::Reader<'a>) -> Result<(i32, &'a str), Invalid> {
    let event = (body.i32()?, body.str()?);
    // Sâu nhất là trong mảng và cấu trúc của `EventGroup`.
    body.skip_variant(2)?;
    body.u32()?;
    Ok(event)
}

fn write_numbers(numbers: &[i32], body: &mut Writer) {
    body.array(4, |body| {
        numbers.iter().for_each(|number| body.i32(*number))
    });
}

fn has(face: &Face, number: i32) -> bool {
    number == 0 || face.lock().menu.item(number).is_some()
}

/// `false`: menu không có mục đó, hay gốc bị bấm.
fn handle(face: &Face, number: i32, event: &str) -> bool {
    if event == "clicked" {
        face.click_item(number)
    } else {
        has(face, number)
    }
}

fn layout(state: &State, parent: i32, depth: i32, names: &Names<'_>) -> Answer {
    let own = row(&state.menu, parent).ok_or_else(Failure::unknown_item)?;
    values("u(ia{sv}av)", |body| {
        body.u32(state.menu.revision());
        body.structure();
        body.i32(parent);
        write_row(&own, names, body);
        body.array(1, |body| {
            // Độ sâu âm là không giới hạn. Chỉ gốc có mục con.
            let children = (parent == 0 && depth != 0).then(|| state.menu.numbers());
            for number in children.into_iter().flatten() {
                body.signature("(ia{sv}av)");
                body.structure();
                body.i32(number);
                let row = row(&state.menu, number).unwrap_or_default();
                write_row(&row, names, body);
                body.array(1, |_| {});
            }
        });
    })
}

/// `numbers` rỗng là mọi mục. Số không có trong menu thì bỏ qua.
fn group(state: &State, mut numbers: Vec<i32>, names: &Names<'_>) -> Answer {
    if numbers.is_empty() {
        numbers = std::iter::once(0).chain(state.menu.numbers()).collect();
    }
    let answer = values("a(ia{sv})", |body| {
        body.array(8, |body| {
            for number in numbers {
                // Hỏi một mục nhiều lần không được làm câu trả lời lớn vô hạn; quá trần thì dừng, và dưới đây là lỗi.
                if body.len() > MAX_SENT {
                    break;
                }
                if let Some(row) = row(&state.menu, number) {
                    body.structure();
                    body.i32(number);
                    write_row(&row, names, body);
                }
            }
        });
    })?;
    if answer.1.len() > MAX_SENT {
        return Err(Failure::too_large());
    }
    Ok(answer)
}

/// Mô tả đối tượng bằng XML. Gốc có thêm hai đối tượng con.
fn introspection(object: Object) -> String {
    const HEAD: &str = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
"#;
    let inside = match object {
        Object::Root => {
            let child = |path: &str, own: &str| {
                let name = path.trim_start_matches('/');
                format!("<node name=\"{name}\">\n{own}{STANDARD_XML}</node>\n")
            };
            child(ITEM_PATH, ITEM_XML) + &child(MENU_PATH, MENU_XML)
        }
        Object::Item => ITEM_XML.into(),
        Object::Menu => MENU_XML.into(),
    };
    format!("{HEAD}<node>\n{STANDARD_XML}{inside}</node>\n")
}

const STANDARD_XML: &str = include_str!("standard.xml");
const ITEM_XML: &str = include_str!("item.xml");
const MENU_XML: &str = include_str!("menu.xml");
