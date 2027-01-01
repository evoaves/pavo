//! Đọc selection `CLIPBOARD` của X11 (ICCCM mục 2), kể cả khi dữ liệu tới từng đợt (INCR): ảnh ở [`read`], văn bản và tệp ở
//! `selection.rs`. Dùng kết nối và cửa sổ riêng, bỏ đi khi xong.
//!
//! Trên Wayland, X server là XWayland, và compositor quyết định cho nó thấy clipboard lúc nào.

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, Property, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::{CURRENT_TIME, NONE};

use super::selection::hidden_window;
use super::{Clock, Incoming, MIME, os};
use crate::runtime::clipboard::ClipboardError;

/// Mỗi lần đọc property nhiều nhất chừng này byte (chia hết cho 4).
const CHUNK: u32 = 256 << 10;
/// Số kiểu nhiều nhất được xem trong `TARGETS`.
const MAX_TARGETS: u32 = 4096;

/// Đọc ảnh vào `incoming`.
pub(super) fn read(
    conn: &RustConnection,
    screen: usize,
    incoming: &mut Incoming,
    clock: &mut Clock,
) -> Result<(), ClipboardError> {
    let atom = |name: &str| -> Result<Atom, ClipboardError> {
        let cookie = conn.intern_atom(false, name.as_bytes()).map_err(os)?;
        Ok(cookie.reply().map_err(os)?.atom)
    };
    let clipboard = atom("CLIPBOARD")?;
    let targets = atom("TARGETS")?;
    let incr = atom("INCR")?;
    let png = atom(MIME)?;
    let property = atom("PAVO_CLIPBOARD_IMAGE")?;

    let Some(reader) = Reader::open(conn, screen, clipboard, incr, clock)? else {
        return Err(ClipboardError::NoImage);
    };
    if !reader.convert(targets, property, clock)? || !reader.targets_include(png, property)? {
        return Err(ClipboardError::NoImage);
    }
    clock.progress();
    match reader.receive(png, property, incoming, clock)? {
        Some(_) => Ok(()),
        None => Err(ClipboardError::NoImage),
    }
}

/// Một lần dán: hỏi bên đang giữ clipboard.
pub(super) struct Reader<'a> {
    conn: &'a RustConnection,
    /// Cửa sổ của ta, nơi bên giữ clipboard đặt dữ liệu.
    window: Window,
    owner: Window,
    clipboard: Atom,
    incr: Atom,
}

impl<'a> Reader<'a> {
    /// `None` nếu không ai giữ clipboard.
    pub(super) fn open(
        conn: &'a RustConnection,
        screen: usize,
        clipboard: Atom,
        incr: Atom,
        clock: &Clock,
    ) -> Result<Option<Self>, ClipboardError> {
        let owner = conn.get_selection_owner(clipboard).map_err(os)?;
        let owner = owner.reply().map_err(os)?.owner;
        if owner == NONE {
            return Ok(None);
        }
        // Để biết ngay khi bên giữ clipboard chết (`DestroyNotify`), không phải chờ hết hạn. Lỗi: nó vừa chết.
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
        conn.change_window_attributes(owner, &watch)
            .map_err(os)?
            .check()
            .map_err(|_| clock.purpose.closed())?;
        let window = hidden_window(conn, screen, EventMask::PROPERTY_CHANGE)?;
        Ok(Some(Self {
            conn,
            window,
            owner,
            clipboard,
            incr,
        }))
    }
}

impl Reader<'_> {
    /// Sự kiện kế tiếp, trong hạn của `clock`. Hỏi hạn trước: một ứng dụng khác có thể gửi sự kiện không ngừng.
    fn next_event(&self, clock: &Clock) -> Result<Event, ClipboardError> {
        loop {
            clock.left()?;
            match self.conn.poll_for_event().map_err(os)? {
                Some(Event::DestroyNotify(event)) if event.window == self.owner => {
                    return Err(clock.purpose.closed());
                }
                Some(event) => return Ok(event),
                None => {
                    clock.wait(self.conn.stream())?;
                }
            }
        }
    }

    /// Xin clipboard ở dạng `target` rồi chép nó vào `incoming`. Trả kiểu mà bên gửi nói (`NONE` nếu nó không đặt gì), hay `None` nếu
    /// nó từ chối. `property` là nơi nhận; mỗi dạng nên có một nơi riêng, để câu trả lời muộn không lẫn vào lời hỏi sau.
    pub(super) fn receive(
        &self,
        target: Atom,
        property: Atom,
        incoming: &mut Incoming,
        clock: &mut Clock,
    ) -> Result<Option<Atom>, ClipboardError> {
        if !self.convert(target, property, clock)? {
            return Ok(None);
        }
        clock.progress();
        if self.kind_and_size(property)?.0 != self.incr {
            let taken = self.take(property, incoming)?;
            return Ok(Some(taken.map_or(NONE, |(kind, _)| kind)));
        }
        // INCR: property chỉ chứa cận dưới của cỡ. Xoá nó là xin đợt đầu, xoá mỗi đợt là xin đợt sau, đợt rỗng là hết.
        let least = self.get(property, 0, 1)?;
        let least = least.value32().and_then(|mut size| size.next());
        incoming.check(least.unwrap_or(0) as usize)?;
        self.delete(property)?;
        // Kiểu của đợt rỗng cuối cùng không nói gì về dữ liệu.
        let mut kind = target;
        loop {
            self.wait_for_part(property, clock)?;
            match self.take(property, incoming)? {
                Some((_, 0)) => return Ok(Some(kind)),
                Some((part, _)) => {
                    kind = part;
                    clock.progress();
                }
                // Property đã mất: không phải một đợt.
                None => {}
            }
        }
    }

    /// Xin clipboard ở dạng `target`, đặt vào `property`; `false` nếu bên giữ nó từ chối.
    fn convert(&self, target: Atom, property: Atom, clock: &Clock) -> Result<bool, ClipboardError> {
        self.conn
            .convert_selection(self.window, self.clipboard, target, property, CURRENT_TIME)
            .map_err(os)?;
        self.conn.flush().map_err(os)?;
        loop {
            if let Event::SelectionNotify(event) = self.next_event(clock)?
                && event.requestor == self.window
                && event.selection == self.clipboard
                && event.target == target
            {
                return Ok(event.property != NONE);
            }
        }
    }

    /// Chờ bên gửi đặt đợt kế tiếp.
    fn wait_for_part(&self, property: Atom, clock: &Clock) -> Result<(), ClipboardError> {
        loop {
            if let Event::PropertyNotify(event) = self.next_event(clock)?
                && event.window == self.window
                && event.atom == property
                && event.state == Property::NEW_VALUE
            {
                return Ok(());
            }
        }
    }

    /// `length` từ 4 byte của property, kể từ từ thứ `offset`.
    fn get(
        &self,
        property: Atom,
        offset: u32,
        length: u32,
    ) -> Result<x11rb::protocol::xproto::GetPropertyReply, ClipboardError> {
        self.conn
            .get_property(false, self.window, property, AtomEnum::ANY, offset, length)
            .map_err(os)?
            .reply()
            .map_err(os)
    }

    /// Kiểu và số byte của property, không chép gì; kiểu `NONE` nếu không có property.
    fn kind_and_size(&self, property: Atom) -> Result<(Atom, u32), ClipboardError> {
        let head = self.get(property, 0, 0)?;
        Ok((head.type_, head.bytes_after))
    }

    fn delete(&self, property: Atom) -> Result<(), ClipboardError> {
        self.conn
            .delete_property(self.window, property)
            .map_err(os)?;
        self.conn.flush().map_err(os)
    }

    fn targets_include(&self, target: Atom, property: Atom) -> Result<bool, ClipboardError> {
        let list = self.get(property, 0, MAX_TARGETS)?;
        let found = list
            .value32()
            .is_some_and(|mut atoms| atoms.any(|atom| atom == target));
        self.delete(property)?;
        Ok(found)
    }

    /// Chép trọn property vào `incoming` rồi xoá nó; trả kiểu và số byte, `None` nếu không có property. Cỡ được kiểm trước khi chép,
    /// và cũng là điểm dừng: bên gửi có thể nối thêm mãi trong lúc ta đọc.
    fn take(
        &self,
        property: Atom,
        incoming: &mut Incoming,
    ) -> Result<Option<(Atom, usize)>, ClipboardError> {
        let (kind, size) = self.kind_and_size(property)?;
        if kind == NONE {
            return Ok(None);
        }
        incoming.check(size as usize)?;
        let mut copied = 0;
        loop {
            let part = self.get(property, copied as u32 / 4, CHUNK / 4)?;
            incoming.push(&part.value)?;
            copied += part.value.len();
            // Rỗng mà còn `bytes_after`: property bị đổi giữa chừng.
            if part.bytes_after == 0 || part.value.is_empty() || copied >= size as usize {
                break;
            }
        }
        self.delete(property)?;
        Ok(Some((kind, copied)))
    }
}
