//! Tests for `entities::document`.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use entities::document::*;
use entities::encoding::{Decoding, Detection, EncodeError};
use entities::selection::Selection;

fn from_bytes(bytes: &[u8]) -> Document {
    let detect = Decoding::Detect(Detection::default());
    Document::from_bytes(1, Path::new("/p/file.txt"), bytes.to_vec(), None, detect)
        .expect("text file")
}

/// The bytes saving writes, with UTF-8 as `default_encoding`.
fn saved(doc: &mut Document) -> Vec<u8> {
    doc.to_bytes(Encoding::Utf8).expect("encodable").bytes
}

// ----- reading and writing files -------------------------------------------------------------------

#[test]
fn new_untitled_documents_are_empty_and_clean() {
    let doc = Document::new_untitled(7, LineEnding::Windows);
    assert_eq!(doc.id, 7);
    assert!(doc.text.is_empty() && doc.path.is_none());
    assert_eq!(doc.line_ending, LineEnding::Windows);
    assert_eq!(doc.encoding, Encoding::Undefined);
    assert_eq!(doc.syntax, "Plain Text");
    assert!(!doc.is_dirty());
}

#[test]
fn crlf_files_are_read_as_lf_and_written_back_as_crlf() {
    let mut doc = from_bytes(b"a\r\nb");
    assert_eq!(doc.text, "a\nb");
    assert_eq!(doc.line_ending, LineEnding::Windows);
    assert_eq!(saved(&mut doc), b"a\r\nb");
}

#[test]
fn cr_files_are_read_as_lf_and_written_back_as_cr() {
    let mut doc = from_bytes(b"a\rb\r");
    assert_eq!(doc.text, "a\nb\n");
    assert_eq!(doc.line_ending, LineEnding::Cr);
    assert_eq!(doc.line_ending.label(), "CR");
    assert_eq!(saved(&mut doc), b"a\rb\r");
}

#[test]
fn a_lone_cr_in_a_unix_or_windows_file_is_text_kept_as_it_is() {
    let mut unix = from_bytes(b"a\nb\rc\n");
    assert_eq!(unix.line_ending, LineEnding::Unix);
    assert_eq!(unix.text, "a\nb\rc\n");
    assert_eq!(saved(&mut unix), b"a\nb\rc\n");

    let mut windows = from_bytes(b"a\r\nb\rc\r\n");
    assert_eq!(windows.line_ending, LineEnding::Windows);
    assert_eq!(windows.text, "a\nb\rc\n");
    assert_eq!(saved(&mut windows), b"a\r\nb\rc\r\n");
}

#[test]
fn lf_files_stay_lf() {
    let mut doc = from_bytes(b"a\nb");
    assert_eq!(doc.line_ending, LineEnding::Unix);
    assert_eq!(saved(&mut doc), b"a\nb");
}

#[test]
fn the_utf8_bom_is_hidden_and_kept() {
    let mut doc = from_bytes(b"\xEF\xBB\xBFhi");
    assert_eq!(doc.text, "hi");
    assert_eq!(doc.encoding, Encoding::Utf8WithBom);
    assert_eq!(saved(&mut doc), b"\xEF\xBB\xBFhi");
}

#[test]
fn invalid_utf8_is_read_in_the_fallback_encoding_and_written_back_in_it() {
    let mut doc = from_bytes(&[b'a', 0xE9, 0x80]);
    assert_eq!(doc.text, "aé€");
    assert_eq!(doc.encoding, Encoding::WINDOWS_1252);
    assert_eq!(saved(&mut doc), vec![b'a', 0xE9, 0x80]);
}

#[test]
fn text_the_encoding_cannot_hold_is_saved_as_utf8() {
    let mut doc = from_bytes(&[b'a', 0xE9]);
    doc.text.push('Ж');
    let encoded = doc.to_bytes(Encoding::Utf8).unwrap();
    assert_eq!(encoded.bytes, "aéЖ".as_bytes());
    assert_eq!(encoded.fell_back_from, Some(Encoding::WINDOWS_1252));
    assert_eq!(doc.encoding, Encoding::Utf8);
}

#[test]
fn plain_ascii_is_undefined_and_takes_the_default_encoding_once_it_is_not() {
    let mut doc = from_bytes(b"abc");
    assert_eq!(doc.encoding, Encoding::Undefined);
    assert_eq!(saved(&mut doc), b"abc");
    assert_eq!(doc.encoding, Encoding::Undefined);

    doc.text.push('é');
    let latin1 = doc.to_bytes(Encoding::LATIN1).unwrap();
    assert_eq!(latin1.bytes, vec![b'a', b'b', b'c', 0xE9]);
    assert_eq!(doc.encoding, Encoding::LATIN1);
}

#[test]
fn a_default_encoding_that_writes_ascii_otherwise_is_taken_at_once() {
    let mut doc = from_bytes(b"ab");
    let encoded = doc.to_bytes(Encoding::Utf16LeWithBom).unwrap();
    assert_eq!(encoded.bytes, vec![0xFF, 0xFE, b'a', 0, b'b', 0]);
    assert_eq!(doc.encoding, Encoding::Utf16LeWithBom);
}

#[test]
fn utf16_files_open_and_are_written_back_with_their_line_endings() {
    let mut doc = from_bytes(&[0xFF, 0xFE, b'a', 0, b'\r', 0, b'\n', 0, b'b', 0]);
    assert_eq!(doc.text, "a\nb");
    assert_eq!(doc.encoding, Encoding::Utf16LeWithBom);
    assert_eq!(doc.line_ending, LineEnding::Windows);
    assert_eq!(
        saved(&mut doc),
        vec![0xFF, 0xFE, b'a', 0, b'\r', 0, b'\n', 0, b'b', 0]
    );
}

#[test]
fn binary_files_open_as_hexadecimal_and_are_written_back_as_bytes() {
    let mut doc = from_bytes(&[b'M', b'Z', 0, 1, 0xFF]);
    assert_eq!(doc.text, "4d5a 0001 ff");
    // (Sublime's layout: a space after each whole group, the odd last byte alone.)
    assert_eq!(doc.encoding, Encoding::Hexadecimal);
    doc.text = "4d5a 0002\nff".into();
    assert_eq!(saved(&mut doc), vec![b'M', b'Z', 0, 2, 0xFF]);
}

#[test]
fn hexadecimal_text_that_is_not_bytes_is_not_saved() {
    let mut doc = from_bytes(&[0, 1]);
    doc.text = "0g".into();
    assert_eq!(
        doc.to_bytes(Encoding::Utf8).unwrap_err(),
        EncodeError::InvalidHexadecimal
    );
}

#[test]
fn binary_files_are_rejected_without_hexadecimal_encoding() {
    let detection = Detection {
        hexadecimal: false,
        ..Detection::default()
    };
    let result = Document::from_bytes(
        1,
        Path::new("x.bin"),
        vec![b'M', b'Z', 0, 1],
        None,
        Decoding::Detect(detection),
    );
    assert_eq!(result.unwrap_err(), DocumentError::Binary);
}

#[test]
fn from_bytes_records_the_path_and_modification_time() {
    let time = UNIX_EPOCH + Duration::from_secs(5);
    let detect = Decoding::Detect(Detection::default());
    let doc =
        Document::from_bytes(3, Path::new("/p/a.rs"), b"x".to_vec(), Some(time), detect).unwrap();
    assert_eq!(doc.path, Some(PathBuf::from("/p/a.rs")));
    assert_eq!(doc.modified_at, Some(time));
    assert!(!doc.is_dirty());
}

// ----- dirty state ---------------------------------------------------------------------------------

#[test]
fn editing_makes_a_document_dirty_until_saved() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text.push('x');
    assert!(doc.is_dirty());
    doc.mark_saved(Path::new("/p/x.txt"), None);
    assert!(!doc.is_dirty());
    assert_eq!(doc.path, Some(PathBuf::from("/p/x.txt")));
}

#[test]
fn undoing_back_to_the_saved_text_is_clean_again() {
    let mut doc = from_bytes(b"abc");
    doc.text.push('d');
    doc.text.pop();
    assert!(!doc.is_dirty());
}

#[test]
fn changing_line_endings_of_a_file_makes_it_dirty() {
    let mut doc = from_bytes(b"a\nb");
    doc.line_ending = LineEnding::Windows;
    assert!(doc.is_dirty());

    let mut untitled = Document::new_untitled(1, LineEnding::Unix);
    untitled.line_ending = LineEnding::Windows;
    assert!(!untitled.is_dirty(), "nothing on disk to differ from");
}

#[test]
fn read_only_documents_are_never_dirty() {
    let mut doc = Document::scratch(1, "Defaults", "{}", "JSON", true);
    doc.text.push('x');
    assert!(!doc.is_dirty());
}

#[test]
fn restoring_unsaved_text_keeps_the_document_dirty() {
    let mut doc = from_bytes(b"saved");
    doc.restore_unsaved_text("unsaved".into());
    assert_eq!(doc.text, "unsaved");
    assert!(doc.is_dirty());
}

#[test]
fn reload_takes_the_new_contents_and_keeps_the_caret_in_range() {
    let mut doc = from_bytes(b"abcdef");
    doc.set_selection(Selection::caret(5));
    doc.text.push('!');
    let revision = doc.selection_revision();

    doc.reload_from(from_bytes(b"ab\r\n"));
    assert_eq!(doc.text, "ab\n");
    assert_eq!(doc.line_ending, LineEnding::Windows);
    assert!(!doc.is_dirty());
    assert_eq!(doc.selection(), Selection::caret(3));
    assert!(doc.selection_revision() > revision);
}

// ----- names ---------------------------------------------------------------------------------------

#[test]
fn name_is_the_file_name() {
    assert_eq!(from_bytes(b"x").name(), "file.txt");
}

#[test]
fn untitled_documents_are_named_after_their_first_line() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    assert_eq!(doc.name(), "untitled");
    doc.text = "   \nsecond".into();
    assert_eq!(doc.name(), "untitled");
    doc.text = "  fn main() {\n}".into();
    assert_eq!(doc.name(), "fn main() {");
    doc.text = "a".repeat(60);
    assert_eq!(doc.name().len(), 40);
}

#[test]
fn scratch_documents_use_their_scratch_name() {
    let doc = Document::scratch(2, "Preferences — Default", "{}", "JSON", true);
    assert_eq!(doc.name(), "Preferences — Default");
    assert_eq!(doc.syntax, "JSON");
    assert!(doc.read_only);
}

#[test]
fn saving_a_scratch_document_turns_it_into_a_file() {
    let mut doc = Document::scratch(2, "Notes", "x", "Plain Text", false);
    doc.mark_saved(Path::new("/p/notes.txt"), None);
    assert_eq!(doc.name(), "notes.txt");
}

#[test]
fn first_line_and_char_count() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "ñandú\nx".into();
    assert_eq!(doc.first_line(), "ñandú");
    assert_eq!(doc.char_count(), 7);
}

// ----- selection and edits -------------------------------------------------------------------------

#[test]
fn commands_bump_the_selection_revision_but_the_view_does_not() {
    let mut doc = from_bytes(b"abc");
    let before = doc.selection_revision();
    doc.sync_selection_from_view(Selection::caret(2));
    assert_eq!(doc.selection_revision(), before);
    assert_eq!(doc.selection(), Selection::caret(2));
    doc.set_selection(Selection::caret(1));
    assert_eq!(doc.selection_revision(), before + 1);
}

#[test]
fn selections_are_clamped_to_the_text() {
    let mut doc = from_bytes(b"abc");
    doc.set_selection(Selection::new(1, 99));
    assert_eq!(doc.selection(), Selection::new(1, 3));
    doc.sync_selection_from_view(Selection::caret(50));
    assert_eq!(doc.selection(), Selection::caret(3));
}

#[test]
fn edit_applies_a_command_and_moves_the_selection() {
    let mut doc = from_bytes(b"abc");
    let changed = doc.edit(|text, _| {
        text.push('d');
        Some(Selection::caret(4))
    });
    assert!(changed);
    assert_eq!(doc.text, "abcd");
    assert_eq!(doc.selection(), Selection::caret(4));
}

#[test]
fn edit_that_does_nothing_keeps_the_selection_revision() {
    let mut doc = from_bytes(b"abc");
    let revision = doc.selection_revision();
    assert!(!doc.edit(|_, _| None));
    assert_eq!(doc.selection_revision(), revision);
}

#[test]
fn added_selections_are_kept_until_the_caret_is_moved_by_hand() {
    let mut doc = from_bytes(b"ab ab ab");
    doc.set_selection(Selection::new(0, 2));
    doc.add_selection(Selection::new(3, 5));
    assert_eq!(doc.selection(), Selection::new(3, 5));
    assert_eq!(doc.extra_selections(), &[Selection::new(0, 2)]);
    assert_eq!(
        doc.selections(),
        vec![Selection::new(0, 2), Selection::new(3, 5)]
    );
    doc.sync_selection_from_view(Selection::new(3, 5));
    assert_eq!(
        doc.extra_selections().len(),
        1,
        "the view reporting the same caret changes nothing"
    );
    doc.sync_selection_from_view(Selection::caret(7));
    assert!(doc.extra_selections().is_empty());
}

#[test]
fn single_selection_and_commands_drop_the_extra_selections() {
    let mut doc = from_bytes(b"ab ab");
    doc.set_selection(Selection::new(0, 2));
    doc.add_selection(Selection::new(3, 5));
    doc.single_selection();
    assert!(doc.extra_selections().is_empty());
    assert_eq!(doc.selection(), Selection::new(3, 5));
    doc.add_selection(Selection::new(0, 2));
    doc.set_selection(Selection::caret(1));
    assert!(doc.extra_selections().is_empty());
}

#[test]
fn edit_all_changes_every_selection_and_keeps_the_primary_one() {
    let mut doc = from_bytes(b"ab ab");
    doc.set_selection(Selection::new(3, 5));
    doc.add_selection(Selection::new(0, 2));
    assert!(doc.edit_all(|text, selections| {
        assert_eq!(selections, &[Selection::new(0, 2), Selection::new(3, 5)]);
        *text = "x x".into();
        vec![Selection::caret(1), Selection::caret(3)]
    }));
    assert_eq!(doc.selection(), Selection::caret(1));
    assert_eq!(doc.extra_selections(), &[Selection::caret(3)]);
}

#[test]
fn edit_all_merges_carets_that_meet() {
    let mut doc = from_bytes(b"abc");
    doc.set_selection(Selection::caret(1));
    doc.add_selection(Selection::caret(2));
    doc.edit_all(|_, _| vec![Selection::caret(1), Selection::caret(1)]);
    assert!(doc.extra_selections().is_empty());
}

#[test]
fn read_only_documents_cannot_be_edited() {
    let mut doc = Document::scratch(1, "Defaults", "{}", "JSON", true);
    assert!(!doc.edit(|text, sel| {
        text.clear();
        Some(sel)
    }));
    assert_eq!(doc.text, "{}");
}

// ----- line endings and encodings ------------------------------------------------------------------

#[test]
fn line_ending_settings() {
    assert_eq!(
        LineEnding::from_setting(Some("windows"), LineEnding::Unix),
        LineEnding::Windows
    );
    assert_eq!(
        LineEnding::from_setting(Some("unix"), LineEnding::Windows),
        LineEnding::Unix
    );
    assert_eq!(
        LineEnding::from_setting(Some("mac"), LineEnding::Windows),
        LineEnding::Unix
    );
    assert_eq!(
        LineEnding::from_setting(Some("cr"), LineEnding::Unix),
        LineEnding::Cr
    );
    assert_eq!(
        LineEnding::from_setting(Some("system"), LineEnding::Windows),
        LineEnding::Windows
    );
    assert_eq!(
        LineEnding::from_setting(None, LineEnding::Unix),
        LineEnding::Unix
    );
}

#[test]
fn labels_for_the_status_bar() {
    assert_eq!(LineEnding::Unix.label(), "Unix");
    assert_eq!(LineEnding::Windows.label(), "Windows");
    assert_eq!(Encoding::Utf8.label(), "UTF-8");
    assert_eq!(Encoding::Utf8WithBom.label(), "UTF-8 with BOM");
    assert_eq!(Encoding::LATIN1.label(), "Western (ISO 8859-1)");
}

#[test]
fn set_selections_replaces_every_selection() {
    let mut doc = from_bytes(b"abcdef");
    doc.add_selection(Selection::caret(1));
    let revision = doc.selection_revision();
    doc.set_selections(
        Selection::caret(4),
        [
            Selection::caret(5),
            Selection::caret(2),
            Selection::caret(4),
            Selection::caret(9),
        ],
    );
    assert_eq!(doc.selection(), Selection::caret(4));
    assert_eq!(
        doc.extra_selections(),
        &[
            Selection::caret(2),
            Selection::caret(5),
            Selection::caret(6)
        ],
        "sorted, clamped, without the primary"
    );
    assert!(
        doc.selection_revision() > revision,
        "the view follows the new primary selection"
    );
}

#[test]
fn replace_range_moves_the_selections_like_sublime() {
    let mut doc = from_bytes(b"abcdef");
    doc.set_selections(
        Selection::caret(4),
        [Selection::caret(2), Selection::new(5, 6)],
    );
    assert!(doc.replace_range(4, 4, "XY"));
    assert_eq!(doc.text, "abcdXYef");
    assert_eq!(
        doc.selection(),
        Selection::caret(6),
        "a caret where text is inserted ends after it"
    );
    assert_eq!(
        doc.extra_selections(),
        &[Selection::caret(2), Selection::new(7, 8)]
    );
    doc.replace_range(1, 3, "");
    assert_eq!(doc.text, "adXYef");
    assert_eq!(doc.selection(), Selection::caret(4));
    assert_eq!(
        doc.extra_selections(),
        &[Selection::caret(1), Selection::new(5, 6)],
        "positions inside go to the end"
    );

    let mut doc = from_bytes(b"abcdef");
    doc.set_selection(Selection::new(2, 5));
    doc.replace_range(4, 4, "XY");
    assert_eq!(
        doc.selection(),
        Selection::new(2, 7),
        "a selection around the insertion grows"
    );

    let mut doc = from_bytes(b"hello");
    doc.set_selection(Selection::new(0, 5));
    doc.replace_range(0, 5, "héllo!");
    assert_eq!(
        doc.selection(),
        Selection::new(0, 6),
        "replacing the selection keeps the new text selected"
    );
    assert!(
        doc.replace_range(10, 2, "x"),
        "out of range positions are clamped"
    );
    assert_eq!(doc.text, "héllo!x");
}

#[test]
fn replace_range_leaves_read_only_documents_alone() {
    let mut doc = Document::scratch(1, "Defaults", "{}", "JSON", true);
    assert!(!doc.replace_range(0, 0, "x"));
    assert_eq!(doc.text, "{}");
}

#[test]
fn the_change_count_grows_with_text_changes_only() {
    let mut doc = from_bytes(b"abc");
    assert_eq!(doc.change_count(), 0);
    doc.set_selection(Selection::caret(1));
    assert_eq!(doc.change_count(), 0, "moving the caret is not a change");
    doc.replace_range(0, 1, "x");
    doc.edit_all(|text, sels| {
        text.push('!');
        sels.to_vec()
    });
    assert_eq!(doc.change_count(), 2);
    doc.note_text_changed();
    assert_eq!(doc.change_count(), 3);
}

fn region_set(key: &str, regions: &[(usize, usize)]) -> RegionSet {
    RegionSet {
        key: key.into(),
        regions: regions.to_vec(),
        scope: "region.redish".into(),
        icon: String::new(),
        flags: 0,
        ..RegionSet::default()
    }
}

#[test]
fn phantoms_move_with_the_text_and_are_erased_by_key_or_id() {
    let mut doc = Document::scratch(1, "s", "one two three", "Plain Text", false);
    let phantom = |id: u64, key: &str, region: (usize, usize)| Phantom {
        id,
        key: key.into(),
        region,
        content: "<b>x</b>".into(),
        layout: 2,
    };
    doc.add_phantom(phantom(1, "lint", (4, 7)));
    doc.add_phantom(phantom(2, "lint", (8, 13)));
    doc.add_phantom(phantom(3, "other", (0, 0)));
    doc.replace_range(0, 0, ">> ");
    let regions: Vec<_> = doc.phantoms().iter().map(|p| p.region).collect();
    assert_eq!(
        regions,
        vec![(7, 10), (11, 16), (3, 3)],
        "an insertion at a caret-like region goes before it"
    );
    // The widget edits the text in place.
    doc.text.insert(0, '#');
    doc.note_text_changed();
    assert_eq!(doc.phantoms()[0].region, (8, 11));
    doc.erase_phantom(1);
    assert_eq!(
        doc.phantoms().iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![2, 3]
    );
    doc.erase_phantoms("lint");
    assert_eq!(
        doc.phantoms().iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![3]
    );
}

#[test]
fn only_persistent_regions_go_to_the_session() {
    let mut doc = from_bytes(b"abcdef");
    doc.add_regions(region_set("kept", &[(1, 3)]));
    let mut persistent = region_set("lint", &[(4, 5)]);
    persistent.flags = PERSISTENT;
    doc.add_regions(persistent);
    let saved = doc.persistent_regions();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].key, "lint");

    let mut restored = Document::new_untitled(2, LineEnding::Unix);
    // The session puts the text back first, as the regions are kept within it.
    restored.replace_range(0, 0, "abcdef");
    restored.restore_regions(saved);
    assert_eq!(restored.regions("lint"), vec![(4, 5)]);
}

#[test]
fn plugin_regions_move_with_the_text() {
    let mut doc = Document::scratch(1, "s", "one two three", "Plain Text", false);
    doc.add_regions(region_set("lint", &[(4, 7), (8, 13)]));
    doc.replace_range(0, 0, ">> ");
    assert_eq!(
        doc.regions("lint"),
        vec![(7, 10), (11, 16)],
        "after an insertion before them"
    );
    doc.replace_range(7, 10, "2");
    assert_eq!(
        doc.regions("lint"),
        vec![(7, 8), (9, 14)],
        "a replaced region covers the new text"
    );
    doc.text.truncate(5);
    doc.note_text_changed();
    assert_eq!(
        doc.regions("lint"),
        vec![(5, 5), (5, 5)],
        "edits made in place: kept within the text"
    );
}

#[test]
fn region_sets_are_replaced_and_erased_by_key() {
    let mut doc = Document::scratch(1, "s", "abcdef", "Plain Text", false);
    doc.add_regions(region_set("a", &[(0, 1)]));
    doc.add_regions(region_set("b", &[(2, 3)]));
    doc.add_regions(region_set("a", &[(4, 5)]));
    assert_eq!(
        doc.region_sets()
            .iter()
            .map(|s| s.key.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"],
        "first-added order"
    );
    assert_eq!(doc.regions("a"), vec![(4, 5)]);
    doc.erase_regions("a");
    assert!(doc.regions("a").is_empty());
    assert_eq!(doc.region_sets().len(), 1);
}

#[test]
fn show_requests_are_counted_and_clamped() {
    let mut doc = Document::scratch(1, "s", "abc", "Plain Text", false);
    assert_eq!(doc.show_request(), None);
    doc.request_show(99, true);
    assert_eq!(
        doc.show_request(),
        Some(ShowRequest {
            point: 3,
            center: true
        })
    );
    doc.request_show(1, false);
    assert_eq!(doc.show_revision(), 2);
}
#[test]
fn regions_follow_edits_the_widget_makes_in_place() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "héllo world".into();
    let set = RegionSet {
        key: "k".into(),
        regions: vec![(6, 11)],
        scope: String::new(),
        icon: String::new(),
        flags: 0,
        ..RegionSet::default()
    };
    doc.add_regions(set);
    doc.text = "XXhéllo world".into();
    doc.note_text_changed();
    assert_eq!(doc.regions("k"), vec![(8, 13)]);
    doc.text = "XXhéllo wor".into();
    doc.note_text_changed();
    assert_eq!(
        doc.regions("k"),
        vec![(8, 11)],
        "deleted text inside the region shrinks it"
    );
}

#[test]
fn text_typed_right_before_a_region_stays_out_of_it() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "hello".into();
    let set = RegionSet {
        key: "k".into(),
        regions: vec![(0, 5)],
        scope: String::new(),
        icon: String::new(),
        flags: 0,
        ..RegionSet::default()
    };
    doc.add_regions(set);
    // The caret is at 0: the "h" went in front, even though the texts read the same either way.
    doc.text = "hhello".into();
    doc.note_text_changed();
    assert_eq!(doc.regions("k"), vec![(1, 6)]);
}

#[test]
fn the_change_log_has_each_edit_with_positions_before_it() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "one\ntwo".into();
    doc.log_text_changes();
    doc.text = "one\ntwao".into();
    doc.note_text_changed();
    doc.replace_range(0, 3, "1");
    let changes = doc.take_text_changes();
    assert_eq!(changes.len(), 2);
    assert_eq!(
        (changes[0].start, changes[0].end, changes[0].text.as_str()),
        (6, 6, "a")
    );
    assert_eq!(changes[0].start_position, (1, 2));
    assert_eq!(
        (changes[1].start, changes[1].end, changes[1].text.as_str()),
        (0, 3, "1")
    );
    assert_eq!(changes[1].end_position, (0, 3));
    assert!(doc.take_text_changes().is_empty());
}

#[test]
fn the_visible_range_is_the_whole_text_until_the_view_reports_it() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "abcdef".into();
    assert_eq!(doc.visible_range(), (0, 6));
    doc.set_visible_range(2, 4);
    assert_eq!(doc.visible_range(), (2, 4));
    doc.text = "abc".into();
    assert_eq!(doc.visible_range(), (2, 3));
}

#[test]
fn folds_merge_move_with_edits_and_unfold_where_touched() {
    let mut doc = Document::new_untitled(1, LineEnding::Unix);
    doc.text = "head\n  a\n  b\nnext\n  c\nend".into();
    assert!(doc.fold(&[(4, 12), (17, 21)]));
    assert!(!doc.fold(&[(5, 8)]), "already folded");
    assert_eq!(doc.folds(), [(4, 12), (17, 21)]);
    // Typing before them moves them.
    doc.replace_range(0, 0, "XX");
    assert_eq!(doc.folds(), [(6, 14), (19, 23)]);
    // An empty region unfolds the fold around it (and says which).
    assert_eq!(doc.unfold(&[(20, 20)]), vec![(19, 23)]);
    assert_eq!(doc.folds(), [(6, 14)]);
    // Deleting the folded text drops the fold.
    doc.replace_range(6, 14, "");
    assert!(doc.folds().is_empty());
    assert!(doc.fold(&[(0, 2)]));
    assert_eq!(doc.unfold_all(), vec![(0, 2)]);
}

#[test]
fn overlapping_selections_become_one_and_the_primary_holds_its_own() {
    let mut doc = from_bytes(b"abcdefghij");
    doc.set_selections(
        Selection::caret(3),
        [
            Selection::new(1, 4),
            Selection::new(6, 8),
            Selection::new(7, 9),
        ],
    );
    assert_eq!(
        doc.selection(),
        Selection::new(1, 4),
        "the caret went into (1, 4)"
    );
    assert_eq!(doc.extra_selections(), &[Selection::new(6, 9)]);
}

#[test]
fn carets_that_meet_in_an_edit_become_one() {
    let mut doc = from_bytes(b"a,b,c");
    doc.set_selections(Selection::caret(2), [Selection::caret(1)]);
    // Each deletes the char before it: "," and "a"; the carets meet at 0.
    assert!(doc.edit_all(|text, selections| {
        for s in selections.iter().rev() {
            let at = s.head - 1;
            text.replace_range(at..at + 1, "");
        }
        vec![Selection::caret(0), Selection::caret(0)]
    }));
    assert_eq!(doc.text, "b,c");
    assert_eq!(doc.selection(), Selection::caret(0));
    assert!(doc.extra_selections().is_empty());
}
