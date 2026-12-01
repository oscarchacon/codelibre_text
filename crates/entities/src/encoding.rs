//! Text encodings: Sublime's names for them (`view.encoding()`, the `encoding` arguments of `save`
//! and `reopen`, `default_encoding`, `fallback_encoding`), how a file's bytes become text and how
//! text becomes bytes again.
//!
//! Detection is Sublime's (`fallback_encoding`'s comment: "ASCII, UTF-8 and UTF-16 encodings will
//! be automatically detected"): a byte order mark, else UTF-16 by its zero bytes, else a file
//! with a null byte is binary (opened as hexadecimal while `enable_hexadecimal_encoding`), else
//! plain ASCII is `Undefined` (saved with `default_encoding`), else UTF-8 when it is valid, else
//! `fallback_encoding`.

use crate::code_pages;

/// A text encoding, by the name Sublime gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// Plain ASCII, or a new file: what it is saved with is `default_encoding`.
    Undefined,
    Utf8,
    Utf8WithBom,
    Utf16Le,
    Utf16LeWithBom,
    Utf16Be,
    Utf16BeWithBom,
    /// One of the single-byte (and GB18030) encodings of Sublime's menus.
    Legacy(Legacy),
    /// The bytes written as hexadecimal digits, 16 a line (files with null bytes).
    Hexadecimal,
}

/// A legacy encoding, by its place in [`LEGACY`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Legacy(u8);

/// How a legacy encoding maps bytes to characters.
enum Codec {
    /// One of the WHATWG encodings `encoding_rs` has.
    Whatwg(&'static encoding_rs::Encoding),
    /// A single-byte code page with ASCII below 0x80 and this table above.
    Table(&'static [char; 128]),
    /// Every byte is the character with its value.
    Latin1,
}

/// The encodings of Sublime's File > Save with Encoding after the Unicode ones, in its order.
const LEGACY: [(&str, Codec); 32] = [
    (
        "Arabic (ISO 8859-6)",
        Codec::Whatwg(encoding_rs::ISO_8859_6),
    ),
    (
        "Arabic (Windows 1256)",
        Codec::Whatwg(encoding_rs::WINDOWS_1256),
    ),
    (
        "Baltic (ISO 8859-4)",
        Codec::Whatwg(encoding_rs::ISO_8859_4),
    ),
    (
        "Baltic (Windows 1257)",
        Codec::Whatwg(encoding_rs::WINDOWS_1257),
    ),
    (
        "Celtic (ISO 8859-14)",
        Codec::Whatwg(encoding_rs::ISO_8859_14),
    ),
    (
        "Central European (ISO 8859-2)",
        Codec::Whatwg(encoding_rs::ISO_8859_2),
    ),
    (
        "Central European (Mac)",
        Codec::Table(&code_pages::MAC_CENTRAL_EUROPEAN),
    ),
    (
        "Central European (Windows 1250)",
        Codec::Whatwg(encoding_rs::WINDOWS_1250),
    ),
    ("Chinese (GB18030)", Codec::Whatwg(encoding_rs::GB18030)),
    (
        "Cyrillic (ISO 8859-5)",
        Codec::Whatwg(encoding_rs::ISO_8859_5),
    ),
    ("Cyrillic (KOI8-R)", Codec::Whatwg(encoding_rs::KOI8_R)),
    ("Cyrillic (KOI8-U)", Codec::Whatwg(encoding_rs::KOI8_U)),
    (
        "Cyrillic (Windows 1251)",
        Codec::Whatwg(encoding_rs::WINDOWS_1251),
    ),
    ("Cyrillic (Windows 866)", Codec::Whatwg(encoding_rs::IBM866)),
    ("DOS (CP 437)", Codec::Table(&code_pages::CP437)),
    (
        "Estonian (ISO 8859-13)",
        Codec::Whatwg(encoding_rs::ISO_8859_13),
    ),
    ("Greek (ISO 8859-7)", Codec::Whatwg(encoding_rs::ISO_8859_7)),
    (
        "Greek (Windows 1253)",
        Codec::Whatwg(encoding_rs::WINDOWS_1253),
    ),
    ("Hebrew (CP 862)", Codec::Table(&code_pages::CP862)),
    (
        "Hebrew (ISO 8859-8)",
        Codec::Whatwg(encoding_rs::ISO_8859_8),
    ),
    (
        "Hebrew (Windows 1255)",
        Codec::Whatwg(encoding_rs::WINDOWS_1255),
    ),
    (
        "Nordic (ISO 8859-10)",
        Codec::Whatwg(encoding_rs::ISO_8859_10),
    ),
    ("Nordic (Windows 865)", Codec::Table(&code_pages::CP865)),
    (
        "Romanian (ISO 8859-16)",
        Codec::Whatwg(encoding_rs::ISO_8859_16),
    ),
    (
        "Turkish (ISO 8859-9)",
        Codec::Table(&code_pages::ISO_8859_9),
    ),
    (
        "Turkish (Windows 1254)",
        Codec::Whatwg(encoding_rs::WINDOWS_1254),
    ),
    (
        "Vietnamese (Windows 1258)",
        Codec::Whatwg(encoding_rs::WINDOWS_1258),
    ),
    ("Western (ISO 8859-1)", Codec::Latin1),
    (
        "Western (ISO 8859-15)",
        Codec::Whatwg(encoding_rs::ISO_8859_15),
    ),
    (
        "Western (ISO 8859-3)",
        Codec::Whatwg(encoding_rs::ISO_8859_3),
    ),
    ("Western (Mac Roman)", Codec::Whatwg(encoding_rs::MACINTOSH)),
    (
        "Western (Windows 1252)",
        Codec::Whatwg(encoding_rs::WINDOWS_1252),
    ),
];

const UNICODE: [(&str, Encoding); 6] = [
    ("UTF-8", Encoding::Utf8),
    ("UTF-8 with BOM", Encoding::Utf8WithBom),
    ("UTF-16 LE", Encoding::Utf16Le),
    ("UTF-16 LE with BOM", Encoding::Utf16LeWithBom),
    ("UTF-16 BE", Encoding::Utf16Be),
    ("UTF-16 BE with BOM", Encoding::Utf16BeWithBom),
];

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
const UTF16_LE_BOM: [u8; 2] = [0xFF, 0xFE];
const UTF16_BE_BOM: [u8; 2] = [0xFE, 0xFF];

/// How much of a file detection looks at (null bytes, UTF-16's zero bytes).
const SNIFF_LEN: usize = 8192;

impl Encoding {
    /// Western (Windows 1252), Sublime's `fallback_encoding`.
    pub const WINDOWS_1252: Encoding = Encoding::Legacy(Legacy(31));
    /// Western (ISO 8859-1).
    pub const LATIN1: Encoding = Encoding::Legacy(Legacy(27));

    /// Sublime's name for it, as `view.encoding()` answers and the status bar shows.
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Undefined => "Undefined",
            Encoding::Legacy(Legacy(index)) => LEGACY[index as usize].0,
            Encoding::Hexadecimal => "Hexadecimal",
            unicode => {
                UNICODE
                    .iter()
                    .find(|(_, e)| *e == unicode)
                    .expect("every Unicode encoding has a name")
                    .0
            }
        }
    }

    /// The encoding a name stands for, ignoring case: Sublime's names (`Western (Windows 1252)`)
    /// and its menus' (`utf-8`, `utf-16 le with bom`), with any of ` `, `-` and `_` between words
    /// (`utf_8`).
    pub fn from_name(name: &str) -> Option<Encoding> {
        let wanted = name.trim();
        let plain = |text: &str| text.to_ascii_lowercase().replace(['-', '_'], " ");
        let matches = |label: &str| plain(label) == plain(wanted);
        Encoding::all()
            .into_iter()
            .chain([Encoding::Undefined])
            .find(|e| matches(e.label()))
            .or_else(|| match wanted.to_ascii_lowercase().as_str() {
                "utf8" => Some(Encoding::Utf8),
                "latin1" | "latin-1" | "iso-8859-1" => Some(Encoding::LATIN1),
                "cp1252" | "windows-1252" => Some(Encoding::WINDOWS_1252),
                _ => None,
            })
    }

    /// The encoding `default_encoding` names: UTF-8 when it names none (or `Undefined`).
    pub fn from_default_setting(value: Option<&str>) -> Encoding {
        match value.and_then(Encoding::from_name) {
            Some(Encoding::Undefined) | None => Encoding::Utf8,
            Some(encoding) => encoding,
        }
    }

    /// Every encoding a file can be saved in, in Sublime's menu order (not `Undefined`).
    pub fn all() -> Vec<Encoding> {
        UNICODE
            .iter()
            .map(|(_, e)| *e)
            .chain((0..LEGACY.len()).map(|i| Encoding::Legacy(Legacy(i as u8))))
            .chain([Encoding::Hexadecimal])
            .collect()
    }

    fn bom(self) -> &'static [u8] {
        match self {
            Encoding::Utf8WithBom => &UTF8_BOM,
            Encoding::Utf16LeWithBom => &UTF16_LE_BOM,
            Encoding::Utf16BeWithBom => &UTF16_BE_BOM,
            _ => &[],
        }
    }

    /// The same encoding with a byte order mark, for the Unicode ones.
    fn with_bom(self) -> Encoding {
        match self {
            Encoding::Utf8 => Encoding::Utf8WithBom,
            Encoding::Utf16Le => Encoding::Utf16LeWithBom,
            Encoding::Utf16Be => Encoding::Utf16BeWithBom,
            other => other,
        }
    }

    fn without_bom(self) -> Encoding {
        match self {
            Encoding::Utf8WithBom => Encoding::Utf8,
            Encoding::Utf16LeWithBom => Encoding::Utf16Le,
            Encoding::Utf16BeWithBom => Encoding::Utf16Be,
            other => other,
        }
    }

    /// Whether detection finds it again on its own (so a reload need not insist on it).
    fn is_detected(self) -> bool {
        matches!(
            self,
            Encoding::Undefined | Encoding::Utf8 | Encoding::Utf8WithBom
        ) || !self.bom().is_empty()
    }
}

/// What detection falls back to: the settings `fallback_encoding` and
/// `enable_hexadecimal_encoding`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detection {
    /// For files that are not UTF-8 (Sublime's default: Western (Windows 1252)).
    pub fallback: Encoding,
    /// Files with null bytes open as hexadecimal; otherwise they do not open.
    pub hexadecimal: bool,
}

impl Default for Detection {
    fn default() -> Self {
        Detection {
            fallback: Encoding::WINDOWS_1252,
            hexadecimal: true,
        }
    }
}

/// How to read a file's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoding {
    /// Find out the encoding.
    Detect(Detection),
    /// In this encoding (`reopen {encoding}`); a byte order mark of its kind is taken off and
    /// kept.
    As(Encoding),
}

impl Decoding {
    /// Reading a file again (a revert, a change on disk): in the encoding it is in, unless
    /// detection would find that one anyway (a byte order mark, UTF-8, ASCII), so a file
    /// another program rewrote in another of those is read right.
    pub fn reloading(current: Encoding, detection: Detection) -> Decoding {
        if current.is_detected() {
            Decoding::Detect(detection)
        } else {
            Decoding::As(current)
        }
    }
}

/// The file has null bytes and `enable_hexadecimal_encoding` is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinaryFile;

/// The text of a file's bytes, and the encoding it was in.
pub fn decode(bytes: &[u8], decoding: Decoding) -> Result<(String, Encoding), BinaryFile> {
    match decoding {
        Decoding::As(Encoding::Undefined) => decode(bytes, Decoding::Detect(Detection::default())),
        Decoding::As(encoding) => {
            let bom = encoding.with_bom().bom();
            if !bom.is_empty() && bytes.starts_with(bom) {
                let plain = encoding.without_bom();
                Ok((decode_in(&bytes[bom.len()..], plain), plain.with_bom()))
            } else {
                let plain = encoding.without_bom();
                Ok((decode_in(bytes, plain), plain))
            }
        }
        Decoding::Detect(detection) => detect(bytes, detection),
    }
}

fn detect(bytes: &[u8], detection: Detection) -> Result<(String, Encoding), BinaryFile> {
    for encoding in [
        Encoding::Utf8WithBom,
        Encoding::Utf16LeWithBom,
        Encoding::Utf16BeWithBom,
    ] {
        if let Some(rest) = bytes.strip_prefix(encoding.bom()) {
            return Ok((decode_in(rest, encoding.without_bom()), encoding));
        }
    }
    if let Some(encoding) = utf16_without_bom(bytes) {
        return Ok((decode_in(bytes, encoding), encoding));
    }
    if bytes.iter().take(SNIFF_LEN).any(|&b| b == 0) {
        return if detection.hexadecimal {
            Ok((hexadecimal(bytes), Encoding::Hexadecimal))
        } else {
            Err(BinaryFile)
        };
    }
    if bytes.is_ascii() {
        return Ok((ascii(bytes), Encoding::Undefined));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok((text.to_string(), Encoding::Utf8)),
        Err(_) => {
            let fallback = match detection.fallback {
                // A Unicode fallback would read most such files wrong: Sublime's default instead.
                Encoding::Legacy(_) => detection.fallback,
                _ => Encoding::WINDOWS_1252,
            };
            Ok((decode_in(bytes, fallback), fallback))
        }
    }
}

/// UTF-16 with no byte order mark: an even length and, in what is looked at, zero bytes only on
/// one side of each pair (the high bytes of Latin text), for at least a quarter of the pairs,
/// and characters that are text (no control characters but white space).
fn utf16_without_bom(bytes: &[u8]) -> Option<Encoding> {
    if bytes.len() < 2 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let sample = &bytes[..bytes.len().min(SNIFF_LEN)];
    let pairs = sample.len() / 2;
    let zeros = |side: usize| {
        sample
            .iter()
            .skip(side)
            .step_by(2)
            .filter(|&&b| b == 0)
            .count()
    };
    let (even, odd) = (zeros(0), zeros(1));
    let encoding = if even == 0 && odd * 4 >= pairs {
        Encoding::Utf16Le
    } else if odd == 0 && even * 4 >= pairs {
        Encoding::Utf16Be
    } else {
        return None;
    };
    let units = utf16_units(bytes, encoding == Encoding::Utf16Le);
    let is_text = |c: char| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\x0C');
    let valid = char::decode_utf16(units).all(|c| c.is_ok_and(is_text));
    valid.then_some(encoding)
}

fn utf16_units(bytes: &[u8], little_endian: bool) -> impl Iterator<Item = u16> + '_ {
    bytes.as_chunks::<2>().0.iter().map(move |&pair| {
        if little_endian {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    })
}

fn ascii(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// The bytes in an encoding with no byte order mark; what cannot be read becomes U+FFFD.
fn decode_in(bytes: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Undefined | Encoding::Utf8 | Encoding::Utf8WithBom => {
            String::from_utf8_lossy(bytes).into_owned()
        }
        Encoding::Utf16Le
        | Encoding::Utf16LeWithBom
        | Encoding::Utf16Be
        | Encoding::Utf16BeWithBom => {
            let little = matches!(encoding, Encoding::Utf16Le | Encoding::Utf16LeWithBom);
            let mut text: String = char::decode_utf16(utf16_units(bytes, little))
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
            if !bytes.len().is_multiple_of(2) {
                text.push(char::REPLACEMENT_CHARACTER);
            }
            text
        }
        Encoding::Legacy(Legacy(index)) => match &LEGACY[index as usize].1 {
            // A byte the encoding gives no character (0xA1 in ISO 8859-6) is read as U+0000,
            // as Sublime 4215 does, so a save writes it as a null byte and keeps the encoding
            // (U+FFFD would make the save fall back to UTF-8).
            Codec::Whatwg(whatwg) => whatwg
                .decode_without_bom_handling(bytes)
                .0
                .replace(char::REPLACEMENT_CHARACTER, "\0"),
            Codec::Table(table) => bytes
                .iter()
                .map(|&b| {
                    if b < 0x80 {
                        b as char
                    } else {
                        table[(b - 0x80) as usize]
                    }
                })
                .collect(),
            Codec::Latin1 => bytes.iter().map(|&b| b as char).collect(),
        },
        Encoding::Hexadecimal => hexadecimal(bytes),
    }
}

/// Sixteen bytes a line, as groups of two bytes in lowercase hexadecimal digits, as Sublime
/// 4215 lays them out: each whole group is followed by a space, or by a line break after the
/// eighth of its line; an odd last byte stands alone with nothing after it.
fn hexadecimal(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 5 / 2 + 1);
    for (group, pair) in bytes.chunks(2).enumerate() {
        for byte in pair {
            text.push_str(&format!("{byte:02x}"));
        }
        if pair.len() == 2 {
            text.push(if group % 8 == 7 { '\n' } else { ' ' });
        }
    }
    text
}

/// Why text could not be written in an encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// A character the encoding has no byte for.
    Unrepresentable,
    /// Hexadecimal text with something other than pairs of hexadecimal digits and white space.
    InvalidHexadecimal,
}

/// The bytes of `text` in `encoding`, with its byte order mark. `Undefined` is UTF-8 (callers
/// first put `default_encoding` in its place).
pub fn encode(text: &str, encoding: Encoding) -> Result<Vec<u8>, EncodeError> {
    let mut bytes = encoding.bom().to_vec();
    match encoding {
        Encoding::Undefined | Encoding::Utf8 | Encoding::Utf8WithBom => {
            bytes.extend_from_slice(text.as_bytes())
        }
        Encoding::Utf16Le | Encoding::Utf16LeWithBom => {
            bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes))
        }
        Encoding::Utf16Be | Encoding::Utf16BeWithBom => {
            bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes))
        }
        Encoding::Legacy(Legacy(index)) => match &LEGACY[index as usize].1 {
            Codec::Whatwg(whatwg) => {
                let (encoded, _, had_errors) = whatwg.encode(text);
                if had_errors {
                    return Err(EncodeError::Unrepresentable);
                }
                bytes.extend_from_slice(&encoded);
            }
            Codec::Table(table) => {
                for c in text.chars() {
                    let byte = if c.is_ascii() {
                        c as u8
                    } else {
                        let at = table.iter().position(|&t| t == c);
                        0x80 + at.ok_or(EncodeError::Unrepresentable)? as u8
                    };
                    bytes.push(byte);
                }
            }
            Codec::Latin1 => {
                for c in text.chars() {
                    bytes.push(u8::try_from(c as u32).map_err(|_| EncodeError::Unrepresentable)?);
                }
            }
        },
        Encoding::Hexadecimal => {
            let digits: Vec<u8> = text
                .chars()
                .filter(|c| !c.is_whitespace())
                .map(|c| c.to_digit(16).map(|d| d as u8))
                .collect::<Option<_>>()
                .ok_or(EncodeError::InvalidHexadecimal)?;
            if !digits.len().is_multiple_of(2) {
                return Err(EncodeError::InvalidHexadecimal);
            }
            bytes.extend(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
        }
    }
    Ok(bytes)
}
