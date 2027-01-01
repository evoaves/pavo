//! Đọc selection `CLIPBOARD` của X11 (ICCCM mục 2), kể cả khi dữ liệu tới từng đợt (INCR). Dùng kết nối và cửa sổ riêng, bỏ đi khi xong.
//!
//! Trên Wayland, X server là XWayland, và compositor quyết định cho nó thấy clipboard lúc nào.

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, CreateWindowAux, EventMask, Property,
    Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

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

    let owner = conn.get_selection_owner(clipboard).map_err(os)?;
    let owner = owner.reply().map_err(os)?.owner;
    if owner == NONE {
        return Err(ClipboardError::NoImage);
    }
    // Để biết ngay khi bên giữ clipboard chết (`DestroyNotify`), không phải chờ hết hạn. Lỗi: nó vừa chết.
    let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    conn.change_window_attributes(owner, &watch)
        .map_err(os)?
        .check()
        .map_err(|_| closed())?;

    let root = conn.setup().roots.get(screen);
    let root = root.ok_or(ClipboardError::Unavailable)?.root;
    let window = conn.generate_id().map_err(os)?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .map_err(os)?;
    let reader = Reader {
        conn,
        window,
        owner,
        clipboard,
        property,
    };

    if !reader.convert(targets, clock)? || !reader.targets_include(png)? {
        return Err(ClipboardError::NoImage);
    }
    clock.progress();
    if !reader.convert(png, clock)? {
        return Err(ClipboardError::NoImage);
    }
    clock.progress();
    if reader.kind_and_size()?.0 != incr {
        return reader.take(incoming).map(drop);
    }
    // INCR: property chỉ chứa cận dưới của cỡ. Xoá nó là xin đợt đầu, xoá mỗi đợt là xin đợt sau, đợt rỗng là hết.
    let least = reader.get(0, 1)?.value32().and_then(|mut size| size.next());
    incoming.check(least.unwrap_or(0) as usize)?;
    reader.delete()?;
    loop {
        reader.wait_for_part(clock)?;
        match reader.take(incoming)? {
            Some(0) => return Ok(()),
            Some(_) => clock.progress(),
            // Property đã mất: không phải một đợt.
            None => {}
        }
    }
}

fn closed() -> ClipboardError {
    ClipboardError::Os("the application that copied the image has closed".into())
}

struct Reader<'a> {
    conn: &'a RustConnection,
    /// Cửa sổ của ta, nơi bên giữ clipboard đặt dữ liệu vào `property`.
    window: Window,
    owner: Window,
    clipboard: Atom,
    property: Atom,
}

impl Reader<'_> {
    /// Sự kiện kế tiếp, trong hạn của `clock`. Hỏi hạn trước: một ứng dụng khác có thể gửi sự kiện không ngừng.
    fn next_event(&self, clock: &Clock) -> Result<Event, ClipboardError> {
        loop {
            clock.left()?;
            match self.conn.poll_for_event().map_err(os)? {
                Some(Event::DestroyNotify(event)) if event.window == self.owner => {
                    return Err(closed());
                }
                Some(event) => return Ok(event),
                None => {
                    clock.wait(self.conn.stream())?;
                }
            }
        }
    }

    /// Xin clipboard ở dạng `target`; `false` nếu bên giữ nó từ chối.
    fn convert(&self, target: Atom, clock: &Clock) -> Result<bool, ClipboardError> {
        self.conn
            .convert_selection(
                self.window,
                self.clipboard,
                target,
                self.property,
                CURRENT_TIME,
            )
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
    fn wait_for_part(&self, clock: &Clock) -> Result<(), ClipboardError> {
        loop {
            if let Event::PropertyNotify(event) = self.next_event(clock)?
                && event.window == self.window
                && event.atom == self.property
                && event.state == Property::NEW_VALUE
            {
                return Ok(());
            }
        }
    }

    /// `length` từ 4 byte của property, kể từ từ thứ `offset`.
    fn get(
        &self,
        offset: u32,
        length: u32,
    ) -> Result<x11rb::protocol::xproto::GetPropertyReply, ClipboardError> {
        self.conn
            .get_property(
                false,
                self.window,
                self.property,
                AtomEnum::ANY,
                offset,
                length,
            )
            .map_err(os)?
            .reply()
            .map_err(os)
    }

    /// Kiểu và số byte của property, không chép gì; kiểu `NONE` nếu không có property.
    fn kind_and_size(&self) -> Result<(Atom, u32), ClipboardError> {
        let head = self.get(0, 0)?;
        Ok((head.type_, head.bytes_after))
    }

    fn delete(&self) -> Result<(), ClipboardError> {
        self.conn
            .delete_property(self.window, self.property)
            .map_err(os)?;
        self.conn.flush().map_err(os)
    }

    fn targets_include(&self, target: Atom) -> Result<bool, ClipboardError> {
        let list = self.get(0, MAX_TARGETS)?;
        let found = list
            .value32()
            .is_some_and(|mut atoms| atoms.any(|atom| atom == target));
        self.delete()?;
        Ok(found)
    }

    /// Chép trọn property vào `incoming` rồi xoá nó; trả số byte, `None` nếu không có property. Cỡ được kiểm trước khi chép.
    fn take(&self, incoming: &mut Incoming) -> Result<Option<usize>, ClipboardError> {
        let (kind, size) = self.kind_and_size()?;
        if kind == NONE {
            return Ok(None);
        }
        incoming.check(size as usize)?;
        let mut copied = 0;
        loop {
            let part = self.get(copied as u32 / 4, CHUNK / 4)?;
            incoming.push(&part.value)?;
            copied += part.value.len();
            // Rỗng mà còn `bytes_after`: property bị đổi giữa chừng.
            if part.bytes_after == 0 || part.value.is_empty() {
                break;
            }
        }
        self.delete()?;
        Ok(Some(copied))
    }
}
