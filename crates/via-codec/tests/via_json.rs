//! VIA JSON: parse/serialize round trip and malformed files.
//!
//! The definition used here is the one EPOMAKER publishes for the Cybrix 16
//! (`crates/via-registry/assets/cybrix16.json`) and the one the vendor bundle
//! describes (`keyLayout` per record, formats.md §1). Nothing here touches HID.

use via_codec::via_json::{Definition, Keymap, LayoutEntry, Matrix, FORMAT_VERSION, KEYMAP_FORMAT_TAG};
use via_codec::{Error, Keycode};

const CYBRIX16: &str = include_str!("../../via-registry/assets/cybrix16.json");

#[test]
fn the_vendor_definition_parses_with_its_real_matrix() {
    let definition = Definition::parse(CYBRIX16).expect("a definição do fornecedor deve ler");
    assert_eq!(definition.name, "Kiiboom Cybrix 16");
    assert_eq!(definition.vendor_id, 0x5343);
    assert_eq!(definition.product_id, 0x0080);
    assert_eq!(definition.matrix_size(), (5, 4));
    assert_eq!(definition.version, FORMAT_VERSION);

    // Four rendered rows over a five-row matrix (row 4 holds only encoders).
    assert_eq!(definition.keymap.len(), 4);
    let encoder = definition
        .keymap
        .iter()
        .flatten()
        .find(|entry| entry.encoder() == Some(0))
        .expect("encoder e0 no layout");
    assert_eq!(encoder.position(), Some((4, 2)));

    // Every label sits inside the matrix, decorators are kept as they came.
    let positions = definition.positions();
    assert_eq!(positions.len(), 19, "16 teclas + 3 encoders");
    assert!(positions.iter().all(|(row, col)| *row < 5 && *col < 4));
    assert_eq!(
        definition
            .keymap
            .iter()
            .flat_map(|row| row.iter())
            .filter(|entry| matches!(entry, LayoutEntry::Decorator(_)))
            .count(),
        4
    );
    assert_eq!(definition.keycodes, vec!["qmk_lighting".to_string()]);
    assert_eq!(definition.custom_keycodes.len(), 1);
    assert_eq!(definition.menus.len(), 1);
}

#[test]
fn parse_serialize_parse_is_stable() {
    let first = Definition::parse(CYBRIX16).unwrap();
    let text = first.to_json().unwrap();
    assert!(text.contains("\"version\": 1"), "versão do formato no arquivo");
    let second = Definition::parse(&text).unwrap();
    assert_eq!(first, second);
    assert_eq!(second.to_json().unwrap(), text, "gravar duas vezes dá os mesmos bytes");
}

#[test]
fn the_geometry_matches_the_matrix_and_layer_count() {
    let definition = Definition::parse(CYBRIX16).unwrap();
    let geometry = definition.geometry(3).unwrap();
    assert_eq!(geometry.layers(), 3);
    assert_eq!(geometry.rows(), 5);
    assert_eq!(geometry.cols(), 4);
    assert_eq!(geometry.bytes(), 3 * 5 * 4 * 2);
}

#[test]
fn a_keymap_round_trips_through_the_tagged_file_and_the_wire_blob() {
    let matrix = Matrix::new(2, 3).unwrap();
    let mut keymap = Keymap::blank("test board", 0x342d, 0x0001, matrix, 2).unwrap();
    keymap.layers[0][0] = Keycode(0x04);
    keymap.layers[0][1] = Keycode(0x05);
    keymap.layers[1][0] = Keycode::TRANSPARENT;
    keymap.layers[1][5] = Keycode(0x00E9);

    let text = keymap.to_json().unwrap();
    assert!(text.contains(KEYMAP_FORMAT_TAG));
    let back = Keymap::parse(&text).unwrap();
    assert_eq!(back, keymap);

    let blob = keymap.to_blob().unwrap();
    assert_eq!(blob.len(), 2 * 2 * 3 * 2);
    assert_eq!(&blob[0..2], &[0x04, 0x00], "keycode little-endian no buffer");
    let from_blob = Keymap::from_blob(
        "test board",
        0x342d,
        0x0001,
        matrix,
        2,
        &blob,
    )
    .unwrap();
    assert_eq!(from_blob, keymap);
}

#[test]
fn a_file_without_a_matrix_is_refused_by_name() {
    let text = r#"{"name":"x","vendorId":"0x342d","productId":"0x0001",
        "layouts":{"keymap":[["0,0"]]}}"#;
    assert_eq!(
        Definition::parse(text).unwrap_err(),
        Error::MissingField { field: "matrix" }
    );
}

#[test]
fn a_truncated_file_is_a_json_error_not_a_panic() {
    let text = &CYBRIX16[..CYBRIX16.len() / 2];
    assert!(matches!(Definition::parse(text), Err(Error::Json(_))));
    assert!(matches!(Keymap::parse("{}"), Err(Error::MissingField { field: "format" })));
}

#[test]
fn a_layout_entry_outside_the_matrix_is_refused() {
    let text = r#"{"name":"x","vendorId":"0x342d","productId":"0x0001",
        "matrix":{"rows":2,"cols":2},
        "layouts":{"keymap":[["0,0","2,0"]]}}"#;
    assert!(matches!(
        Definition::parse(text).unwrap_err(),
        Error::InvalidField { field: "layouts.keymap", .. }
    ));
}

#[test]
fn a_definition_with_a_newer_version_is_refused() {
    let text = r#"{"version":7,"name":"x","vendorId":"0x342d","productId":"0x0001",
        "matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#;
    assert_eq!(
        Definition::parse(text).unwrap_err(),
        Error::UnsupportedFormatVersion { found: 7, current: 1 }
    );
}

#[test]
fn a_bad_usb_id_is_named_with_its_field() {
    let text = r#"{"name":"x","vendorId":"zz","productId":"0x0001",
        "matrix":{"rows":1,"cols":1},"layouts":{"keymap":[["0,0"]]}}"#;
    assert!(matches!(
        Definition::parse(text).unwrap_err(),
        Error::InvalidField { field: "vendorId", .. }
    ));
}

#[test]
fn a_keymap_layer_that_does_not_fill_the_matrix_is_refused() {
    let text = format!(
        r#"{{"format":"{KEYMAP_FORMAT_TAG}","version":1,"name":"x",
            "vendor_id":"0x342d","product_id":"0x0001",
            "matrix":{{"rows":2,"cols":2}},"layers":[[0,1,2]]}}"#
    );
    assert_eq!(
        Keymap::parse(&text).unwrap_err(),
        Error::KeymapShape { layer: 0, found: 3, expected: 4 }
    );
}

#[test]
fn a_keymap_with_the_wrong_tag_or_version_is_refused() {
    let wrong_tag = r#"{"format":"something-else","version":1,"name":"x",
        "vendor_id":"0x342d","product_id":"0x0001",
        "matrix":{"rows":1,"cols":1},"layers":[[0]]}"#;
    assert!(matches!(
        Keymap::parse(wrong_tag).unwrap_err(),
        Error::UnknownFormat { .. }
    ));

    let wrong_version = r#"{"format":"epomaker-via-keymap","version":2,"name":"x",
        "vendor_id":"0x342d","product_id":"0x0001",
        "matrix":{"rows":1,"cols":1},"layers":[[0]]}"#;
    assert_eq!(
        Keymap::parse(wrong_version).unwrap_err(),
        Error::UnsupportedFormatVersion { found: 2, current: 1 }
    );
}
