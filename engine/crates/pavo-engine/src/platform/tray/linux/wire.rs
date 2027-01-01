//! Kiểu dữ liệu và thông điệp D-Bus trên dây, chỉ phần mà khay, thông báo và hộp thoại chọn tệp cần (ADR 0024 QĐ-2).
//!
//! Dữ liệu từ bus là **không tin cậy**: tiến trình nào cùng phiên cũng gửi tới được. Mọi độ dài được kiểm trước khi cấp phát, độ sâu
//! lồng nhau có trần, và thông điệp hỏng mà biết chỗ kết thúc thì bị bỏ qua, không làm mất kết nối.

use std::io::{self, Read};

/// Thân dài nhất được đọc vào bộ nhớ. Desktop chỉ gửi mã số, tên và token.
pub(super) const MAX_BODY: usize = 1024 * 1024;
/// Phần trường của header dài nhất được đọc vào bộ nhớ.
pub(super) const MAX_FIELDS: usize = 64 * 1024;
/// Trần của giao thức cho một mảng, và cho cả thông điệp.
const MAX_ARRAY: usize = 64 * 1024 * 1024;
const MAX_MESSAGE: usize = 128 * 1024 * 1024;
/// Thông điệp dài nhất mà khay gửi: không mảng nào trong đó vượt trần của giao thức.
pub(super) const MAX_SENT: usize = MAX_ARRAY;
/// Số tầng mảng, số tầng cấu trúc của một chữ ký, và tổng số tầng của một giá trị kể cả variant.
const MAX_ARRAYS: usize = 32;
const MAX_STRUCTS: usize = 32;
const MAX_DEPTH: usize = 64;
/// Độ dài của phần đầu cố định, tính cả độ dài của phần trường.
const START: usize = 16;

/// Dữ liệu trái giao thức, và trái ở chỗ nào.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Invalid(pub(super) &'static str);

type Parsed<T> = Result<T, Invalid>;

fn check(valid: bool, problem: &'static str) -> Parsed<()> {
    valid.then_some(()).ok_or(Invalid(problem))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }
}

/// `types` tách sau kiểu trọn vẹn đầu tiên. `arrays`, `structs`: số tầng đang bao ngoài.
fn split_type(types: &[u8], arrays: usize, structs: usize) -> Parsed<(&[u8], &[u8])> {
    const BROKEN: Invalid = Invalid("invalid signature");
    let end = type_end(types, arrays, structs)?;
    types.split_at_checked(end).ok_or(BROKEN)
}

fn type_end(types: &[u8], arrays: usize, structs: usize) -> Parsed<usize> {
    const BROKEN: Invalid = Invalid("invalid signature");
    check(
        arrays <= MAX_ARRAYS && structs <= MAX_STRUCTS,
        "the types are nested too deeply",
    )?;
    let (code, rest) = types.split_first().ok_or(BROKEN)?;
    match code {
        b'a' => match rest.split_first() {
            // Mục của từ điển: chỉ đứng ngay trong mảng, khoá là kiểu cơ bản, đúng một giá trị.
            Some((b'{', entry)) => {
                let (key, value) = entry.split_first().ok_or(BROKEN)?;
                check(is_basic(*key), "invalid signature")?;
                let end = type_end(value, arrays + 1, structs)?;
                check(value.get(end) == Some(&b'}'), "invalid signature")?;
                Ok(end + 4)
            }
            _ => Ok(type_end(rest, arrays + 1, structs)? + 1),
        },
        b'(' => {
            let mut at = type_end(rest, arrays, structs + 1)?;
            while rest.get(at) != Some(&b')') {
                at += type_end(rest.get(at..).ok_or(BROKEN)?, arrays, structs + 1)?;
            }
            Ok(at + 2)
        }
        b'v' => Ok(1),
        code if is_basic(*code) => Ok(1),
        _ => Err(BROKEN),
    }
}

fn is_basic(code: u8) -> bool {
    b"ybnqiuxtdhsog".contains(&code)
}

fn check_signature(types: &[u8]) -> Parsed<()> {
    let mut rest = types;
    while !rest.is_empty() {
        rest = split_type(rest, 0, 0)?.1;
    }
    Ok(())
}

fn alignment(code: u8) -> usize {
    match code {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// Tên gồm các phần cách nhau bằng dấu chấm, tối đa 255 byte. `dash`: cho phép `-`; `digit`: phần được bắt đầu bằng chữ số.
fn is_dotted(name: &str, dash: bool, digit: bool) -> bool {
    let part = |part: &str| {
        let allowed = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || (dash && c == b'-');
        let first = part.bytes().next();
        first.is_some_and(|c| digit || !c.is_ascii_digit()) && part.bytes().all(allowed)
    };
    name.len() <= 255 && name.contains('.') && name.split('.').all(part)
}

/// Tên giao diện; tên lỗi theo cùng luật.
pub(super) fn is_interface(name: &str) -> bool {
    is_dotted(name, false, false)
}

fn is_bus_name(name: &str) -> bool {
    match name.strip_prefix(':') {
        Some(unique) => name.len() <= 255 && is_dotted(unique, true, true),
        None => is_dotted(name, true, false),
    }
}

fn is_member(name: &str) -> bool {
    name.len() <= 255
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn is_object_path(path: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    };
    path == "/"
        || path
            .strip_prefix('/')
            .is_some_and(|path| path.split('/').all(part))
}

/// Đọc các giá trị nối tiếp nhau. `data` bắt đầu ở một chỗ chia hết cho 8 của thông điệp.
pub(super) struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    endian: Endian,
}

impl<'a> Reader<'a> {
    pub(super) fn new(data: &'a [u8], endian: Endian) -> Self {
        Self {
            data,
            at: 0,
            endian,
        }
    }

    fn take(&mut self, count: usize) -> Parsed<&'a [u8]> {
        const SHORT: Invalid = Invalid("the data ends too early");
        let end = self.at.checked_add(count).ok_or(SHORT)?;
        let bytes = self.data.get(self.at..end).ok_or(SHORT)?;
        self.at = end;
        Ok(bytes)
    }

    fn align(&mut self, alignment: usize) -> Parsed<()> {
        let padding = self.at.next_multiple_of(alignment) - self.at;
        let padding = self.take(padding)?;
        check(padding.iter().all(|byte| *byte == 0), "padding is not zero")
    }

    pub(super) fn u8(&mut self) -> Parsed<u8> {
        Ok(self.take(1)?.first().copied().unwrap_or_default())
    }

    pub(super) fn u32(&mut self) -> Parsed<u32> {
        self.align(4)?;
        let bytes = self.take(4)?.try_into();
        let bytes = bytes.map_err(|_| Invalid("the data ends too early"))?;
        Ok(self.endian.u32(bytes))
    }

    pub(super) fn i32(&mut self) -> Parsed<i32> {
        self.u32().map(u32::cast_signed)
    }

    fn length(&mut self) -> Parsed<usize> {
        usize::try_from(self.u32()?).map_err(|_| Invalid("a length is too large"))
    }

    pub(super) fn bool(&mut self) -> Parsed<bool> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Invalid("a boolean is neither 0 nor 1")),
        }
    }

    pub(super) fn str(&mut self) -> Parsed<&'a str> {
        let length = self.length()?;
        let bytes = self.take(length)?;
        check(self.u8()? == 0, "a string does not end with NUL")?;
        check(!bytes.contains(&0), "a string contains NUL")?;
        std::str::from_utf8(bytes).map_err(|_| Invalid("a string is not UTF-8"))
    }

    pub(super) fn object_path(&mut self) -> Parsed<&'a str> {
        let path = self.str()?;
        check(is_object_path(path), "invalid object path")?;
        Ok(path)
    }

    fn signature(&mut self) -> Parsed<&'a [u8]> {
        let length = self.u8()?;
        let types = self.take(length.into())?;
        check(self.u8()? == 0, "a signature does not end with NUL")?;
        check_signature(types)?;
        Ok(types)
    }

    /// Mảng mà phần tử bắt đầu ở chỗ chia hết cho `alignment`. `element` phải đọc ít nhất một byte.
    pub(super) fn array<T>(
        &mut self,
        alignment: usize,
        mut element: impl FnMut(&mut Self) -> Parsed<T>,
    ) -> Parsed<Vec<T>> {
        let length = self.length()?;
        check(length <= MAX_ARRAY, "an array is too long")?;
        // Phần đệm trước phần tử đầu có cả khi mảng rỗng, và không tính vào độ dài.
        self.align(alignment)?;
        let left = self.data.len().saturating_sub(self.at);
        check(length <= left, "an array is longer than its message")?;
        let end = self.at + length;
        let mut elements = Vec::new();
        while self.at < end {
            elements.push(element(self)?);
        }
        check(self.at == end, "an array ends inside an element")?;
        Ok(elements)
    }

    /// Một cấu trúc bắt đầu ở đây.
    pub(super) fn structure(&mut self) -> Parsed<()> {
        self.align(8)
    }

    /// Chữ ký của variant; giá trị đi ngay sau.
    pub(super) fn variant(&mut self) -> Parsed<&'a [u8]> {
        let types = self.signature()?;
        let (_, rest) = split_type(types, 0, 0)?;
        check(rest.is_empty(), "a variant does not have one type")?;
        Ok(types)
    }

    /// Đọc và kiểm một variant mà khay không dùng tới giá trị. `depth`: số tầng đang bao ngoài nó.
    pub(super) fn skip_variant(&mut self, depth: usize) -> Parsed<()> {
        let types = self.variant()?;
        self.skip(types, depth + 1).map(drop)
    }

    /// Đọc và kiểm một giá trị của kiểu đầu tiên trong `types`; trả các kiểu còn lại. Đệ quy tối đa [`MAX_DEPTH`] tầng.
    fn skip<'t>(&mut self, types: &'t [u8], depth: usize) -> Parsed<&'t [u8]> {
        check(depth <= MAX_DEPTH, "the values are nested too deeply")?;
        let (code, rest) = types.split_first().ok_or(Invalid("a type is missing"))?;
        match *code {
            b'b' => self.bool().map(drop)?,
            b's' => self.str().map(drop)?,
            b'o' => self.object_path().map(drop)?,
            b'g' => self.signature().map(drop)?,
            b'v' => self.skip_variant(depth)?,
            // Số thứ tự của một mô tả tệp đi kèm. Ta không xin nhận mô tả tệp, nên số nào cũng trỏ ra ngoài.
            b'h' => return Err(Invalid("a file descriptor did not arrive")),
            b'a' => {
                let (element, after) = split_type_in_array(rest)?;
                let code = element.first().copied().unwrap_or_default();
                self.array(alignment(code), |reader| {
                    reader.skip(element, depth + 1).map(drop)
                })?;
                return Ok(after);
            }
            // Mục của từ điển cùng tầng với mảng của nó.
            open @ (b'(' | b'{') => {
                self.align(8)?;
                let inside = depth + usize::from(open == b'(');
                let mut fields = rest;
                loop {
                    match fields.split_first() {
                        Some((b')' | b'}', after)) => return Ok(after),
                        _ => fields = self.skip(fields, inside)?,
                    }
                }
            }
            code => {
                let size = alignment(code);
                self.align(size)?;
                self.take(size)?;
            }
        }
        Ok(rest)
    }

    pub(super) fn finish(&self) -> Parsed<()> {
        check(
            self.at == self.data.len(),
            "there is data after the last value",
        )
    }
}

/// Như [`split_type`] cho kiểu phần tử của mảng, có thể là mục của từ điển. Chữ ký đã được kiểm.
fn split_type_in_array(types: &[u8]) -> Parsed<(&[u8], &[u8])> {
    if types.first() != Some(&b'{') {
        return split_type(types, 0, 0);
    }
    let value = types.get(2..).unwrap_or_default();
    let end = type_end(value, 0, 0)? + 3;
    types
        .split_at_checked(end)
        .ok_or(Invalid("invalid signature"))
}

/// Ghi các giá trị nối tiếp nhau, luôn little-endian.
#[derive(Debug, Default)]
pub(super) struct Writer(Vec<u8>);

impl Writer {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    fn align(&mut self, alignment: usize) {
        self.0.resize(self.0.len().next_multiple_of(alignment), 0);
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.align(4);
        self.0.extend(value.to_le_bytes());
    }

    pub(super) fn i32(&mut self, value: i32) {
        self.u32(value.cast_unsigned());
    }

    /// [`MAX_SENT`] chặn thông điệp dài hơn trước khi gửi, nên độ dài bị cắt ở đây không bao giờ ra ngoài.
    fn length(&mut self, length: usize) {
        self.u32(u32::try_from(length).unwrap_or(u32::MAX));
    }

    pub(super) fn bool(&mut self, value: bool) {
        self.u32(value.into());
    }

    /// Chuỗi hoặc đường dẫn. Mọi chữ của ứng dụng đã qua `without_nul`.
    pub(super) fn str(&mut self, text: &str) {
        self.length(text.len());
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    /// Chữ ký, cũng là phần đầu của một variant. Khay chỉ dùng chữ ký viết sẵn, ngắn hơn 255.
    pub(super) fn signature(&mut self, types: &'static str) {
        self.0.push(types.len() as u8);
        self.0.extend(types.as_bytes());
        self.0.push(0);
    }

    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        self.length(bytes.len());
        self.0.extend(bytes);
    }

    pub(super) fn structure(&mut self) {
        self.align(8);
    }

    pub(super) fn array(&mut self, alignment: usize, elements: impl FnOnce(&mut Self)) {
        self.u32(0);
        let length_end = self.0.len();
        self.align(alignment);
        let start = self.0.len();
        elements(self);
        let length = u32::try_from(self.0.len() - start).unwrap_or(u32::MAX);
        if let Some(place) = self.0.get_mut(length_end - 4..length_end) {
            place.copy_from_slice(&length.to_le_bytes());
        }
    }

    pub(super) fn strings(&mut self, texts: &[&str]) {
        self.array(4, |writer| texts.iter().for_each(|text| writer.str(text)));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Call = 1,
    Return = 2,
    Error = 3,
    Signal = 4,
}

const NO_REPLY: u8 = 1;

/// Thông điệp nhận được. Header đã kiểm; thân thì chưa, tới khi [`Message::arguments`] đọc nó.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Message {
    pub(super) kind: Kind,
    /// Bên gọi không chờ trả lời.
    pub(super) no_reply: bool,
    pub(super) serial: u32,
    pub(super) path: Option<String>,
    pub(super) interface: Option<String>,
    pub(super) member: Option<String>,
    pub(super) error: Option<String>,
    pub(super) reply_to: Option<u32>,
    pub(super) sender: Option<String>,
    signature: Vec<u8>,
    endian: Endian,
    body: Vec<u8>,
}

/// Một lần đọc từ bus.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Incoming {
    Message(Message),
    /// Thân dài hơn trần ([`MAX_BODY`] nếu bên đọc không chọn khác), đã bỏ; header thì đúng.
    TooLarge(Message),
    /// Sai giao thức, hoặc loại chưa biết: đã đọc hết, bỏ qua.
    Ignored(Invalid),
}

fn lost(problem: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, problem)
}

fn discard(input: &mut impl Read, count: usize) -> io::Result<()> {
    let count = count as u64;
    if io::copy(&mut input.take(count), &mut io::sink())? < count {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn read_exact(input: &mut impl Read, count: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; count];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

impl Message {
    /// Đọc một thông điệp. `Err`: kết nối đã hết, hoặc không còn biết thông điệp kết thúc ở đâu.
    pub(super) fn read(input: &mut impl Read) -> io::Result<Incoming> {
        Self::read_up_to(input, MAX_BODY)
    }

    /// Như [`Message::read`], với trần khác cho thân.
    pub(super) fn read_up_to(input: &mut impl Read, max_body: usize) -> io::Result<Incoming> {
        let mut start = [0; START];
        input.read_exact(&mut start)?;
        let [order, kind, flags, version, numbers @ ..] = start;
        let endian = match order {
            b'l' => Endian::Little,
            b'B' => Endian::Big,
            _ => return Err(lost("a message has an unknown byte order")),
        };
        if version != 1 {
            return Err(lost("a message has an unknown protocol version"));
        }
        let mut numbers = Reader::new(&numbers, endian);
        let mut number = || numbers.u32().map_err(|Invalid(problem)| lost(problem));
        let (body, serial, fields) = (number()? as usize, number()?, number()? as usize);
        let too_large = body > MAX_MESSAGE || fields > MAX_ARRAY;
        // Header được đệm cho chia hết cho 8, cả khi không có thân.
        if too_large || START + fields.next_multiple_of(8) + body > MAX_MESSAGE {
            return Err(lost("a message is longer than D-Bus allows"));
        }
        let padded = fields.next_multiple_of(8);
        if fields > MAX_FIELDS {
            discard(input, padded + body)?;
            return Ok(Incoming::Ignored(Invalid("the header is too long")));
        }
        let header = read_exact(input, padded)?;
        let large = body > max_body;
        let body = if large {
            discard(input, body)?;
            Vec::new()
        } else {
            read_exact(input, body)?
        };
        let kind = match kind {
            1 => Kind::Call,
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => return Ok(Incoming::Ignored(Invalid("unknown message type"))),
        };
        let mut message = Self {
            kind,
            no_reply: flags & NO_REPLY != 0,
            serial,
            path: None,
            interface: None,
            member: None,
            error: None,
            reply_to: None,
            sender: None,
            signature: Vec::new(),
            endian,
            body,
        };
        Ok(match message.read_fields(&header, fields) {
            Err(problem) => Incoming::Ignored(problem),
            Ok(()) if large => Incoming::TooLarge(message),
            Ok(()) => Incoming::Message(message),
        })
    }

    /// `header`: phần trường kể cả phần đệm cuối; `length`: độ dài không tính phần đệm đó.
    fn read_fields(&mut self, header: &[u8], length: usize) -> Parsed<()> {
        check(self.serial != 0, "the serial is 0")?;
        let mut reader = Reader::new(header, self.endian);
        let mut seen = 0u16;
        while reader.at < length {
            reader.structure()?;
            let code = reader.u8()?;
            check(code != 0, "a header field has the code 0")?;
            if code > 9 {
                // Trường của bản giao thức sau: phải bỏ qua. Nó nằm trong mảng và cấu trúc.
                reader.skip_variant(2)?;
                continue;
            }
            check(seen & (1 << code) == 0, "a header field appears twice")?;
            seen |= 1 << code;
            let types = reader.variant()?;
            let expected: &[u8] = match code {
                1 => b"o",
                5 | 9 => b"u",
                8 => b"g",
                _ => b"s",
            };
            check(types == expected, "a header field has the wrong type")?;
            let mut name = |valid: fn(&str) -> bool| {
                let name = reader.str()?;
                check(valid(name), "a header field has an invalid name")?;
                Ok(Some(name.to_owned()))
            };
            match code {
                1 => self.path = name(is_object_path)?,
                2 => self.interface = name(is_interface)?,
                3 => self.member = name(is_member)?,
                4 => self.error = name(is_interface)?,
                // Nơi nhận: bus chỉ chuyển tới thông điệp của ta.
                6 => drop(name(is_bus_name)?),
                7 => self.sender = name(is_bus_name)?,
                5 => {
                    let serial = reader.u32()?;
                    check(serial != 0, "the reply serial is 0")?;
                    self.reply_to = Some(serial);
                }
                8 => self.signature = reader.signature()?.to_vec(),
                // Số mô tả tệp đi kèm: ta không xin nhận, nên bus không gửi.
                _ => check(reader.u32()? == 0, "file descriptors did not arrive")?,
            }
        }
        check(reader.at == length, "the header ends inside a field")?;
        reader.align(8)?;
        let complete = match self.kind {
            Kind::Call => self.path.is_some() && self.member.is_some(),
            Kind::Return => self.reply_to.is_some(),
            Kind::Error => self.error.is_some() && self.reply_to.is_some(),
            Kind::Signal => {
                self.path.is_some() && self.interface.is_some() && self.member.is_some()
            }
        };
        check(complete, "a required header field is missing")
    }

    /// Đọc thân: chữ ký phải đúng là `types`, và `read` phải đọc tới hết.
    pub(super) fn arguments<'a, T>(
        &'a self,
        types: &str,
        read: impl FnOnce(&mut Reader<'a>) -> Parsed<T>,
    ) -> Parsed<T> {
        check(
            self.signature == types.as_bytes(),
            "the arguments have the wrong types",
        )?;
        let mut reader = Reader::new(&self.body, self.endian);
        let arguments = read(&mut reader)?;
        reader.finish()?;
        Ok(arguments)
    }

    /// Lời của một thông điệp lỗi, để báo cho ứng dụng.
    pub(super) fn problem(&self) -> String {
        let name = self.error.as_deref().unwrap_or("unknown error");
        match self.arguments("s", |reader| reader.str()) {
            Ok(text) => format!("{name}: {text}"),
            Err(_) => name.to_owned(),
        }
    }
}

/// Thông điệp gửi đi. Chuỗi rỗng, số 0: không có trường đó.
#[derive(Debug)]
pub(super) struct Outgoing<'a> {
    pub(super) kind: Kind,
    pub(super) path: &'a str,
    pub(super) interface: &'a str,
    pub(super) member: &'a str,
    pub(super) error: &'a str,
    pub(super) reply_to: u32,
    pub(super) destination: &'a str,
    pub(super) signature: &'static str,
    pub(super) body: Writer,
}

impl<'a> Outgoing<'a> {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            path: "",
            interface: "",
            member: "",
            error: "",
            reply_to: 0,
            destination: "",
            signature: "",
            body: Writer::default(),
        }
    }

    pub(super) fn call(
        destination: &'a str,
        path: &'a str,
        interface: &'a str,
        member: &'a str,
    ) -> Self {
        Self {
            destination,
            path,
            interface,
            member,
            ..Self::new(Kind::Call)
        }
    }

    pub(super) fn signal(path: &'a str, interface: &'a str, member: &'a str) -> Self {
        Self {
            path,
            interface,
            member,
            ..Self::new(Kind::Signal)
        }
    }

    pub(super) fn reply(call: &'a Message) -> Self {
        Self {
            reply_to: call.serial,
            destination: call.sender.as_deref().unwrap_or_default(),
            ..Self::new(Kind::Return)
        }
    }

    pub(super) fn error(call: &'a Message, error: &'a str, text: &str) -> Self {
        let reply = Self {
            kind: Kind::Error,
            error,
            ..Self::reply(call)
        };
        reply.with("s", |body| body.str(text))
    }

    pub(super) fn with(mut self, signature: &'static str, body: impl FnOnce(&mut Writer)) -> Self {
        self.signature = signature;
        body(&mut self.body);
        self
    }

    /// Các byte để gửi. `None`: dài hơn [`MAX_SENT`].
    pub(super) fn encode(&self, serial: u32) -> Option<Vec<u8>> {
        let body = u32::try_from(self.body.len()).ok()?;
        let mut writer = Writer(vec![b'l', self.kind as u8, 0, 1]);
        writer.u32(body);
        writer.u32(serial);
        writer.array(8, |writer| {
            let texts = [
                (1, "o", self.path),
                (2, "s", self.interface),
                (3, "s", self.member),
                (4, "s", self.error),
                (6, "s", self.destination),
            ];
            for (code, types, text) in texts {
                if !text.is_empty() {
                    writer.structure();
                    writer.0.push(code);
                    writer.signature(types);
                    writer.str(text);
                }
            }
            if self.reply_to != 0 {
                writer.structure();
                writer.0.push(5);
                writer.signature("u");
                writer.u32(self.reply_to);
            }
            if !self.signature.is_empty() {
                writer.structure();
                writer.0.push(8);
                writer.signature("g");
                writer.signature(self.signature);
            }
        });
        writer.align(8);
        (writer.len() + self.body.len() <= MAX_SENT).then(|| {
            writer.0.extend(&self.body.0);
            writer.0
        })
    }
}

#[cfg(test)]
impl Message {
    pub(super) fn body(&self) -> &[u8] {
        &self.body
    }

    /// Kiểm cả thân theo chữ ký của nó, như bus làm. Khay thì chỉ đọc những thân mà nó hiểu.
    pub(super) fn check_body(&self) -> Parsed<()> {
        let mut reader = Reader::new(&self.body, self.endian);
        let mut types = &*self.signature;
        while !types.is_empty() {
            types = reader.skip(types, 0)?;
        }
        reader.finish()
    }
}
