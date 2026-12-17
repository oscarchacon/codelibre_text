//! Tests for `entities::encoding`.

use entities::encoding::*;

fn detect(bytes: &[u8]) -> (String, Encoding) {
    decode(bytes, Decoding::Detect(Detection::default())).expect("not binary")
}

fn named(name: &str) -> Encoding {
    Encoding::from_name(name).unwrap_or_else(|| panic!("{name} is an encoding"))
}

// ----- names -----------------------------------------------------------------------------------------

#[test]
fn every_encoding_of_sublimes_save_menu_in_its_order() {
    let labels: Vec<&str> = Encoding::all().into_iter().map(Encoding::label).collect();
    assert_eq!(labels.len(), 39);
    assert_eq!(
        labels[..7],
        [
            "UTF-8",
            "UTF-8 with BOM",
            "UTF-16 LE",
            "UTF-16 LE with BOM",
            "UTF-16 BE",
            "UTF-16 BE with BOM",
            "Arabic (ISO 8859-6)"
        ]
    );
    assert_eq!(labels[37], "Western (Windows 1252)");
    assert_eq!(labels[38], "Hexadecimal");
}

#[test]
fn names_are_found_ignoring_case_as_the_menus_write_them() {
    assert_eq!(named("utf-8"), Encoding::Utf8);
    assert_eq!(named("utf-8 with bom"), Encoding::Utf8WithBom);
    assert_eq!(named("utf-16 le with bom"), Encoding::Utf16LeWithBom);
    assert_eq!(named("UTF-16 BE"), Encoding::Utf16Be);
    assert_eq!(named("Western (Windows 1252)"), Encoding::WINDOWS_1252);
    assert_eq!(named("western (iso 8859-1)"), Encoding::LATIN1);
    assert_eq!(named("Undefined"), Encoding::Undefined);
    assert_eq!(named("hexadecimal"), Encoding::Hexadecimal);
    assert_eq!(named("utf_8"), Encoding::Utf8);
    assert_eq!(named("latin1"), Encoding::LATIN1);
    assert_eq!(Encoding::from_name("Klingon"), None);
}

#[test]
fn every_name_finds_its_encoding_again() {
    for encoding in Encoding::all() {
        assert_eq!(Encoding::from_name(encoding.label()), Some(encoding));
    }
}

// ----- detection -------------------------------------------------------------------------------------

#[test]
fn byte_order_marks_come_first() {
    assert_eq!(
        detect(b"\xEF\xBB\xBFa"),
        ("a".into(), Encoding::Utf8WithBom)
    );
    assert_eq!(
        detect(&[0xFF, 0xFE, b'a', 0]),
        ("a".into(), Encoding::Utf16LeWithBom)
    );
    assert_eq!(
        detect(&[0xFE, 0xFF, 0, b'a']),
        ("a".into(), Encoding::Utf16BeWithBom)
    );
}

#[test]
fn utf16_without_a_bom_is_found_by_its_zero_bytes() {
    assert_eq!(
        detect(&[b'h', 0, b'i', 0, b'\n', 0]),
        ("hi\n".into(), Encoding::Utf16Le)
    );
    assert_eq!(
        detect(&[0, b'h', 0, b'i']),
        ("hi".into(), Encoding::Utf16Be)
    );
}

#[test]
fn bytes_that_only_look_like_utf16_are_binary() {
    // Zeros on one side, but control characters.
    assert_eq!(detect(&[0, 1, 0, 2]).1, Encoding::Hexadecimal);
}

#[test]
fn files_with_null_bytes_are_hexadecimal_or_binary() {
    assert_eq!(
        detect(&[b'a', 0, 0, 0, 0xAB]),
        ("6100 0000 ab".into(), Encoding::Hexadecimal)
    );
    let off = Detection {
        hexadecimal: false,
        ..Detection::default()
    };
    assert_eq!(
        decode(&[b'a', 0, 1], Decoding::Detect(off)),
        Err(BinaryFile)
    );
}

#[test]
fn hexadecimal_lines_hold_sixteen_bytes_as_sublime_lays_them_out() {
    // What Sublime 4215 shows for 0..32, 0..33 and 0..40.
    let hex = |n: u8| detect(&(0..n).collect::<Vec<u8>>()).0;
    let two_lines =
        "0001 0203 0405 0607 0809 0a0b 0c0d 0e0f\n1011 1213 1415 1617 1819 1a1b 1c1d 1e1f\n";
    assert_eq!(hex(32), two_lines);
    assert_eq!(hex(33), format!("{two_lines}20"));
    assert_eq!(hex(40), format!("{two_lines}2021 2223 2425 2627 "));
}

#[test]
fn plain_ascii_is_undefined_and_utf8_is_utf8() {
    assert_eq!(detect(b"abc"), ("abc".into(), Encoding::Undefined));
    assert_eq!(detect(b""), ("".into(), Encoding::Undefined));
    assert_eq!(detect("año".as_bytes()), ("año".into(), Encoding::Utf8));
}

#[test]
fn anything_else_is_read_in_the_fallback_encoding() {
    assert_eq!(detect(&[0x80]), ("€".into(), Encoding::WINDOWS_1252));
    let cyrillic = Detection {
        fallback: named("Cyrillic (Windows 1251)"),
        ..Detection::default()
    };
    assert_eq!(
        decode(&[0xC0, 0xE1], Decoding::Detect(cyrillic)),
        Ok(("Аб".into(), named("Cyrillic (Windows 1251)")))
    );
}

#[test]
fn a_unicode_fallback_is_not_taken_for_bytes_that_are_not_unicode() {
    let utf16 = Detection {
        fallback: Encoding::Utf16Le,
        ..Detection::default()
    };
    assert_eq!(
        decode(&[0xE9], Decoding::Detect(utf16)).unwrap().1,
        Encoding::WINDOWS_1252
    );
}

// ----- a given encoding ------------------------------------------------------------------------------

#[test]
fn a_given_encoding_is_read_and_its_bom_kept() {
    let utf16 = Decoding::As(Encoding::Utf16Le);
    assert_eq!(
        decode(&[0xFF, 0xFE, b'a', 0], utf16),
        Ok(("a".into(), Encoding::Utf16LeWithBom))
    );
    assert_eq!(
        decode(&[b'a', 0], utf16),
        Ok(("a".into(), Encoding::Utf16Le))
    );
    assert_eq!(
        decode("é".as_bytes(), Decoding::As(Encoding::LATIN1)),
        Ok(("Ã©".into(), Encoding::LATIN1))
    );
}

#[test]
fn reloading_insists_only_on_encodings_detection_would_miss() {
    let detection = Detection::default();
    assert_eq!(
        Decoding::reloading(Encoding::Utf8, detection),
        Decoding::Detect(detection)
    );
    assert_eq!(
        Decoding::reloading(Encoding::Utf16BeWithBom, detection),
        Decoding::Detect(detection)
    );
    assert_eq!(
        Decoding::reloading(Encoding::Utf16Be, detection),
        Decoding::As(Encoding::Utf16Be)
    );
    let koi8 = named("Cyrillic (KOI8-R)");
    assert_eq!(Decoding::reloading(koi8, detection), Decoding::As(koi8));
}

// ----- writing ---------------------------------------------------------------------------------------

#[test]
fn every_encoding_writes_back_what_it_read() {
    // The characters each encoding has at 0xC0-0xC1, read and written again.
    for encoding in Encoding::all() {
        if matches!(encoding, Encoding::Hexadecimal) || encoding.label().starts_with("UTF") {
            continue;
        }
        let bytes = [b'a', 0xE0, 0xE1];
        let (text, read) = decode(&bytes, Decoding::As(encoding)).unwrap();
        if text.contains('\0') {
            continue; // A byte the encoding does not use (GB18030 reads two at a time).
        }
        assert_eq!(read, encoding);
        assert_eq!(
            encode(&text, encoding),
            Ok(bytes.to_vec()),
            "{}",
            encoding.label()
        );
    }
}

#[test]
fn the_tables_python_codecs_gave_are_right_where_they_differ_from_latin1() {
    let text = |name: &str, byte: u8| decode(&[byte], Decoding::As(named(name))).unwrap().0;
    assert_eq!(text("DOS (CP 437)", 0x80), "Ç");
    assert_eq!(text("Hebrew (CP 862)", 0x80), "א");
    assert_eq!(text("Nordic (Windows 865)", 0x9B), "ø");
    assert_eq!(text("Turkish (ISO 8859-9)", 0xF0), "ğ");
    assert_eq!(text("Central European (Mac)", 0x80), "Ä");
    assert_eq!(text("Western (ISO 8859-1)", 0x80), "\u{80}");
}

#[test]
fn unicode_encodings_write_their_bom() {
    assert_eq!(
        encode("a", Encoding::Utf8WithBom),
        Ok(b"\xEF\xBB\xBFa".to_vec())
    );
    assert_eq!(encode("a", Encoding::Utf16Le), Ok(vec![b'a', 0]));
    assert_eq!(
        encode("a", Encoding::Utf16BeWithBom),
        Ok(vec![0xFE, 0xFF, 0, b'a'])
    );
    assert_eq!(
        encode("😀", Encoding::Utf16Le),
        Ok(vec![0x3D, 0xD8, 0x00, 0xDE])
    );
}

#[test]
fn characters_an_encoding_lacks_are_an_error() {
    assert_eq!(
        encode("Ж", Encoding::LATIN1),
        Err(EncodeError::Unrepresentable)
    );
    assert_eq!(
        encode("Ж", Encoding::WINDOWS_1252),
        Err(EncodeError::Unrepresentable)
    );
    assert_eq!(
        encode("€", named("DOS (CP 437)")),
        Err(EncodeError::Unrepresentable)
    );
}

#[test]
fn hexadecimal_text_is_pairs_of_digits_between_white_space() {
    assert_eq!(
        encode("0aFF\n10", Encoding::Hexadecimal),
        Ok(vec![0x0A, 0xFF, 0x10])
    );
    assert_eq!(
        encode("0a1", Encoding::Hexadecimal),
        Err(EncodeError::InvalidHexadecimal)
    );
    assert_eq!(
        encode("zz", Encoding::Hexadecimal),
        Err(EncodeError::InvalidHexadecimal)
    );
}
