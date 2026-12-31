//! Thông điệp D-Bus dựng từng byte cho test, đúng và hỏng, cả hai thứ tự byte.
//!
//! Không dùng `wire.rs`, để lỗi của bộ ghi không che lỗi của bộ đọc. `linux/tests.rs` đưa các mẫu này cho bộ đọc của khay;
//! `tests/tray_dbus_wire.rs` đưa cùng các mẫu cho `dbus-daemon` thật và đòi cùng phán quyết.

pub(super) const MENU_PATH: &str = "/MenuBar";
pub(super) const MENU: &str = "com.canonical.dbusmenu";
const ITEM_PATH: &str = "/StatusNotifierItem";
const ITEM: &str = "org.kde.StatusNotifierItem";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Order {
    #[default]
    Little,
    Big,
}

pub(super) const ORDERS: [Order; 2] = [Order::Little, Order::Big];

/// Các giá trị nối tiếp nhau.
pub(super) struct Values {
    bytes: Vec<u8>,
    order: Order,
}

/// Các byte mà `write` ghi.
pub(super) fn values(order: Order, write: impl FnOnce(&mut Values)) -> Vec<u8> {
    let bytes = Vec::new();
    let mut values = Values { bytes, order };
    write(&mut values);
    values.bytes
}

impl Values {
    pub(super) fn align(&mut self, alignment: usize) {
        let length = self.bytes.len().next_multiple_of(alignment);
        self.bytes.resize(length, 0);
    }

    fn number<const N: usize>(&mut self, little: [u8; N]) {
        self.align(N);
        match self.order {
            Order::Little => self.bytes.extend(little),
            Order::Big => self.bytes.extend(little.iter().rev()),
        }
    }

    pub(super) fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.number(value.to_le_bytes());
    }

    pub(super) fn i32(&mut self, value: i32) {
        self.number(value.to_le_bytes());
    }

    pub(super) fn text(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.bytes.extend(text.as_bytes());
        self.byte(0);
    }

    /// Chữ ký, cũng là phần đầu của một variant.
    pub(super) fn types(&mut self, types: &str) {
        self.byte(types.len() as u8);
        self.bytes.extend(types.as_bytes());
        self.byte(0);
    }

    pub(super) fn array(&mut self, alignment: usize, elements: impl FnOnce(&mut Self)) {
        self.u32(0);
        let place = self.bytes.len() - 4;
        self.align(alignment);
        let start = self.bytes.len();
        elements(self);
        let length = (self.bytes.len() - start) as u32;
        let length = match self.order {
            Order::Little => length.to_le_bytes(),
            Order::Big => length.to_be_bytes(),
        };
        self.bytes[place..place + 4].copy_from_slice(&length);
    }
}

/// Một thông điệp. Chuỗi rỗng, số 0: không có trường đó.
#[derive(Clone)]
pub(super) struct Sample<'a> {
    pub(super) order: Order,
    pub(super) kind: u8,
    pub(super) flags: u8,
    pub(super) serial: u32,
    pub(super) path: &'a str,
    pub(super) interface: &'a str,
    pub(super) member: &'a str,
    pub(super) error: &'a str,
    pub(super) reply_to: u32,
    pub(super) destination: &'a str,
    pub(super) sender: &'a str,
    pub(super) types: &'a str,
    pub(super) body: Vec<u8>,
}

impl Default for Sample<'_> {
    fn default() -> Self {
        Self {
            order: Order::Little,
            kind: 1,
            flags: 0,
            serial: 1,
            path: "",
            interface: "",
            member: "",
            error: "",
            reply_to: 0,
            destination: "",
            sender: "",
            types: "",
            body: Vec::new(),
        }
    }
}

impl Sample<'_> {
    pub(super) fn bytes(&self) -> Vec<u8> {
        let texts = [
            (1, "o", self.path),
            (2, "s", self.interface),
            (3, "s", self.member),
            (4, "s", self.error),
            (6, "s", self.destination),
            (7, "s", self.sender),
        ];
        let mut bytes = values(self.order, |header| {
            header.byte(match self.order {
                Order::Little => b'l',
                Order::Big => b'B',
            });
            header.byte(self.kind);
            header.byte(self.flags);
            header.byte(1);
            header.u32(self.body.len() as u32);
            header.u32(self.serial);
            header.array(8, |fields| {
                for (code, types, text) in texts {
                    if !text.is_empty() {
                        fields.align(8);
                        fields.byte(code);
                        fields.types(types);
                        fields.text(text);
                    }
                }
                if self.reply_to != 0 {
                    fields.align(8);
                    fields.byte(5);
                    fields.types("u");
                    fields.u32(self.reply_to);
                }
                if !self.types.is_empty() {
                    fields.align(8);
                    fields.byte(8);
                    fields.types("g");
                    fields.types(self.types);
                }
            });
            header.align(8);
        });
        bytes.extend(&self.body);
        bytes
    }
}

/// Các thông điệp đúng, mỗi loại một, đủ các kiểu dữ liệu. Đầu tiên là `Event`, thứ tám là một lỗi, cuối cùng là `Ping`.
pub(super) fn samples(order: Order) -> Vec<Vec<u8>> {
    let call = |path, interface, member, types, write: &dyn Fn(&mut Values)| Sample {
        order,
        path,
        interface,
        member,
        sender: ":1.7",
        destination: ":1.8",
        types,
        body: values(order, |body| write(body)),
        ..Sample::default()
    };
    let properties = "org.freedesktop.DBus.Properties";
    let answer = |kind, error, types, write: &dyn Fn(&mut Values)| Sample {
        order,
        kind,
        error,
        reply_to: 9,
        destination: ":1.7",
        types,
        body: values(order, |body| write(body)),
        ..Sample::default()
    };
    let messages = [
        call(MENU_PATH, MENU, "Event", "isvu", &|body| {
            body.i32(1);
            body.text("clicked");
            body.types("a{sv}");
            body.array(8, |body| {
                body.text("khoá");
                body.types("(ya(xs)bd)");
                body.align(8);
                body.byte(1);
                body.array(8, |body| {
                    for (number, text) in [(2i64, "ă"), (3, "")] {
                        body.align(8);
                        body.number(number.to_le_bytes());
                        body.text(text);
                    }
                });
                body.u32(1);
                body.number(2.5f64.to_le_bytes());
            });
            body.u32(5);
        }),
        call(MENU_PATH, MENU, "EventGroup", "a(isvu)", &|body| {
            body.array(8, |body| {
                body.i32(1);
                body.text("clicked");
                body.types("(oaaq)");
                body.align(8);
                body.text("/a/b_1");
                body.array(4, |body| {
                    body.array(2, |body| body.number(7u16.to_le_bytes()));
                    body.array(2, |_| {});
                });
                body.u32(0);
            });
        }),
        call(MENU_PATH, MENU, "GetLayout", "iias", &|body| {
            body.i32(0);
            body.i32(-1);
            body.array(4, |body| {
                body.text("label");
                body.text("type");
            });
        }),
        call(MENU_PATH, MENU, "GetGroupProperties", "aias", &|body| {
            body.array(4, |body| {
                body.i32(1);
                body.i32(2);
            });
            body.array(4, |_| {});
        }),
        call(ITEM_PATH, ITEM, "ProvideXdgActivationToken", "s", &|body| {
            body.text("token");
        }),
        call(ITEM_PATH, properties, "Set", "ssv", &|body| {
            body.text(ITEM);
            body.text("Id");
            body.types("ad");
            body.array(8, |body| body.number(1.5f64.to_le_bytes()));
        }),
        answer(2, "", "v", &|body| {
            body.types("b");
            body.u32(1);
        }),
        answer(3, "a.b.C", "s", &|body| body.text("lời")),
        Sample {
            order,
            kind: 4,
            path: "/x",
            interface: "a.b",
            member: "C",
            types: "st",
            body: values(order, |body| {
                body.text("x");
                body.number(1u64.to_le_bytes());
            }),
            ..Sample::default()
        },
        call("/", "org.freedesktop.DBus.Peer", "Ping", "", &|_| {}),
    ];
    messages.iter().map(Sample::bytes).collect()
}

/// Số giả ngẫu nhiên có hạt giống cố định (xorshift64).
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Mỗi mẫu của [`samples`] bị đảo vài byte ngẫu nhiên, 3000 lần. Lần nào chạy cũng ra cùng các thông điệp.
pub(super) fn damaged() -> Vec<Vec<u8>> {
    let mut random = Random(0x7061_766f_6462_7573);
    let mut all = Vec::new();
    for sample in ORDERS.into_iter().flat_map(samples) {
        for _ in 0..3000 {
            let mut bytes = sample.clone();
            for _ in 0..=random.below(3) {
                let at = random.below(bytes.len());
                bytes[at] = match random.below(4) {
                    0 => bytes[at] ^ (1 << random.below(8)),
                    1 => random.below(256) as u8,
                    2 => 0,
                    // Các mã kiểu và số nhỏ: hay ra thứ gần đúng.
                    _ => b"ybnqiuxtdhsogav(){}\x01\x02\x04\x08\x09\x0a"[random.below(25)],
                };
            }
            all.push(bytes);
        }
    }
    all
}

/// Lời gọi `Event` tới menu với thân `body` có chữ ký `types`, đúng hay sai.
pub(super) fn event(types: &str, body: &[u8]) -> Vec<u8> {
    let call = Sample {
        path: MENU_PATH,
        interface: MENU,
        member: "Event",
        types,
        body: body.to_vec(),
        ..Sample::default()
    };
    call.bytes()
}

/// Thân là `count` variant lồng nhau, trong cùng là một byte.
pub(super) fn variants(count: usize) -> Vec<u8> {
    let mut body = b"\x01v\0".repeat(count - 1);
    body.extend(b"\x01y\0\x07");
    body
}

/// Chữ ký, thân, và thân đó có đúng giao thức không.
pub(super) fn bodies() -> Vec<(String, Vec<u8>, bool)> {
    let string = |bytes: &[u8]| {
        let mut body = (bytes.len() as u32).to_le_bytes().to_vec();
        body.extend(bytes);
        body.push(0);
        body
    };
    let good: [(&str, Vec<u8>); 6] = [
        ("s", string("ệ".as_bytes())),
        ("o", string(b"/a/B_9")),
        ("o", string(b"/")),
        ("b", vec![1, 0, 0, 0]),
        ("a{sv}", vec![0; 8]),
        ("yi", vec![1, 0, 0, 0, 2, 0, 0, 0]),
    ];
    let bad: [(&str, Vec<u8>); 28] = [
        ("s", string(b"\xff")),
        ("s", string(b"\xed\xa0\x80")),
        ("s", string(b"a\0b")),
        ("s", vec![1, 0, 0, 0, b'a', b'b']),
        ("o", string(b"")),
        ("o", string(b"a")),
        ("o", string(b"/a/")),
        ("o", string(b"//a")),
        ("o", string(b"/a-b")),
        ("b", vec![2, 0, 0, 0]),
        // Phần đệm khác 0, kể cả trước mảng rỗng.
        ("yi", vec![1, 1, 0, 0, 2, 0, 0, 0]),
        ("h", vec![0; 4]),
        ("a{sv}", vec![0, 0, 0, 0, 1, 0, 0, 0]),
        ("a{sv}", vec![0; 4]),
        // Dữ liệu thừa.
        ("y", vec![1, 2]),
        ("", vec![1]),
        // Variant không có kiểu, hay có hai.
        ("v", vec![0, 0]),
        ("v", vec![2, b'y', b'y', 0, 1, 1]),
        // Chữ ký sai.
        ("a", vec![0; 4]),
        ("()", vec![0; 8]),
        ("{sv}", vec![0; 8]),
        ("a{vs}", vec![0; 8]),
        ("a{sss}", vec![0; 8]),
        // Độ dài sai.
        ("ay", u32::MAX.to_le_bytes().to_vec()),
        ("ai", 64u32.to_le_bytes().to_vec()),
        ("s", u32::MAX.to_le_bytes().to_vec()),
        ("ai", [6u32.to_le_bytes(), [0; 4], [0; 4]].concat()),
        ("v", vec![255, b'y', 0]),
    ];
    let mut all = Vec::new();
    for (types, body) in good {
        all.push((types.to_owned(), body, true));
    }
    for (types, body) in bad {
        all.push((types.to_owned(), body, false));
    }
    all
}

/// Như [`bodies`], lồng nhau tới đúng trần và quá trần: 32 tầng mảng, 32 tầng cấu trúc, 64 tầng tất cả.
pub(super) fn nested() -> Vec<(String, Vec<u8>, bool)> {
    let mut all = Vec::new();
    for (count, valid) in [(64, true), (65, false), (300_000, false)] {
        all.push(("v".to_owned(), variants(count), valid));
    }
    for (count, valid) in [(32, true), (33, false), (254, false)] {
        all.push(("a".repeat(count) + "y", vec![0; 4], valid));
    }
    for (count, valid) in [(32, true), (33, false)] {
        let types = "(".repeat(count) + "y" + &")".repeat(count);
        all.push((types, vec![7], valid));
    }
    all.push(("(".repeat(255), Vec::new(), false));
    all
}
