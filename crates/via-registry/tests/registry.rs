//! The registry is only worth shipping if every file in it is the real thing
//! and still fits the codec. These tests re-check all ten definitions from the
//! bytes embedded in the binary, not from the download directory.

use epomaker_registry::{Family, Registry};
use via_codec::{MAX_COLS, MAX_ROWS};
use via_registry::{definitions, entry, for_usb_id, layers, sources, validate, Problem, UsbId};

/// model, vendor id, product id, rows, cols, physical keys.
const EXPECTED: &[(&str, u16, u16, u8, u8, usize)] = &[
    ("Galaxy100", 0x342d, 0xe489, 6, 19, 101),
    ("Split70", 0x342d, 0xe491, 10, 9, 72),
    ("Split65", 0x342d, 0xe4c6, 12, 9, 69),
    ("Luma84", 0x342d, 0xe4d2, 6, 16, 84),
    ("Luma100", 0x342d, 0xe506, 6, 19, 100),
    ("Jade75", 0x342d, 0xe4fe, 6, 15, 80),
    ("LOOP 65", 0x342d, 0xe473, 5, 15, 70),
    ("LOOP 75", 0x342d, 0xe472, 6, 15, 86),
    ("Moonshadow V2", 0x28e9, 0x3021, 6, 15, 82),
    ("Cybrix 16", 0x5343, 0x0080, 5, 4, 19),
];

#[test]
fn every_embedded_file_parses() {
    assert_eq!(definitions().len(), EXPECTED.len());
    for board in definitions() {
        let definition = board
            .parse()
            .unwrap_or_else(|problem| panic!("{} does not parse: {problem}", board.asset));
        assert!(definition.name().is_some(), "{} has no name", board.asset);
        assert!(
            definition
                .layout_names()
                .iter()
                .any(|name| name == "keymap"),
            "{} has no keymap layout",
            board.asset
        );
    }
}

#[test]
fn every_definition_matches_its_record() {
    for board in definitions() {
        let definition = board.parse().expect("parse");
        assert_eq!(
            definition.usb(),
            board.usb(),
            "{} declares a different USB id than its record",
            board.asset
        );
        assert_eq!(
            definition.name(),
            Some(board.definition_name),
            "{} declares a different name than its record",
            board.asset
        );
        definition.check(board.usb()).expect("definition is usable");
    }

    for (model, vendor, product, rows, cols, keys) in EXPECTED {
        let board = entry(model).expect("model is registered");
        assert_eq!((board.vendor_id, board.product_id), (*vendor, *product));
        let definition = board.parse().expect("parse");
        assert_eq!(definition.matrix().rows, *rows, "{model} rows");
        assert_eq!(definition.matrix().cols, *cols, "{model} cols");
        assert_eq!(definition.key_count(), *keys, "{model} keys");
    }
}

#[test]
fn every_definition_usb_id_is_in_the_catalog() {
    let catalog = Registry::embedded();
    for board in definitions() {
        let matches = catalog.by_usb_ids(board.vendor_id, board.product_id);
        assert!(
            !matches.is_empty(),
            "{} declares {:04x}:{:04x}, which the catalog does not carry",
            board.model,
            board.vendor_id,
            board.product_id
        );
        assert!(
            matches
                .iter()
                .any(|device| device.family() == Family::QmkVia),
            "{} is in the catalog but not as QMK/VIA",
            board.model
        );
    }
}

#[test]
fn every_catalog_qmk_via_board_is_usable() {
    let catalog = Registry::embedded();
    let boards: Vec<_> = catalog
        .devices()
        .iter()
        .filter(|device| device.family() == Family::QmkVia)
        .collect();
    assert_eq!(boards.len(), EXPECTED.len(), "catalog count changed");

    for device in boards {
        let board = for_usb_id(device.vendor_id, device.product_id)
            .unwrap_or_else(|| panic!("{} has no definition", device.label()));
        let definition = board.parse().expect("parse");
        definition
            .check(UsbId {
                vendor_id: device.vendor_id,
                product_id: device.product_id,
            })
            .expect("definition drives via-codec");
    }
}

#[test]
fn layer_count_and_keymap_size_agree_with_the_matrix() {
    for board in definitions() {
        let definition = board.parse().expect("parse");
        let matrix = definition.matrix();
        let slots = definition.keymap_slots();

        assert_eq!(slots, matrix.rows as usize * matrix.cols as usize);
        assert!(matrix.rows >= 1 && matrix.rows <= MAX_ROWS);
        assert!(matrix.cols >= 1 && matrix.cols <= MAX_COLS);
        assert!(
            definition.key_count() <= slots,
            "{} places {} keys in {slots} slots",
            board.asset,
            definition.key_count()
        );

        // Every named slot is real and named once.
        let mut seen = std::collections::BTreeSet::new();
        for position in definition.positions() {
            assert!(
                matrix.contains(position.row, position.col),
                "{} names {position} outside {}x{}",
                board.asset,
                matrix.rows,
                matrix.cols
            );
            assert!(
                seen.insert(*position),
                "{} names {position} twice",
                board.asset
            );
        }

        // A VIA definition carries no layer count, so the flat keymap is sized
        // from the count the firmware reports. Whatever that count is, the
        // geometry it produces must agree with the definition's own matrix.
        match definition.declared_layers() {
            Some(layers) => {
                assert!((1..=via_codec::MAX_LAYERS).contains(&layers));
                assert!(definition.key_count() <= layers as usize * slots);
                let geometry = definition.geometry(layers).expect("geometry");
                assert_eq!(geometry.bytes(), layers as usize * slots * 2);
            }
            None => {
                for layers in [1u8, 2, 4, via_codec::MAX_LAYERS] {
                    let geometry = definition.geometry(layers).expect("geometry");
                    assert_eq!(geometry.rows(), matrix.rows);
                    assert_eq!(geometry.cols(), matrix.cols);
                    assert_eq!(geometry.layers(), layers);
                    assert_eq!(geometry.bytes(), layers as usize * slots * 2);
                }
            }
        }
    }
}

#[test]
fn layers_are_read_from_the_device_not_the_file() {
    for (model, ..) in EXPECTED {
        assert_eq!(layers(model), None, "{model} must not invent a layer count");
    }
    assert_eq!(layers("not-a-keyboard"), None);
}

#[test]
fn lookup_accepts_usb_ids_and_loose_model_names() {
    for (model, vendor, product, ..) in EXPECTED {
        assert_eq!(for_usb_id(*vendor, *product).map(|b| b.model), Some(*model));
        assert_eq!(entry(model).map(|b| b.model), Some(*model));
    }
    assert_eq!(entry("loop65").map(|b| b.model), Some("LOOP 65"));
    assert_eq!(entry("Loop-75").map(|b| b.model), Some("LOOP 75"));
    assert_eq!(
        entry("moonshadowv2").map(|b| b.model),
        Some("Moonshadow V2")
    );
    assert!(for_usb_id(0x342d, 0xffff).is_none());
}

#[test]
fn validate_reports_all_ten_usable() {
    let reports = validate();
    assert_eq!(reports.len(), EXPECTED.len());
    for report in &reports {
        assert_eq!(
            report.verdict.as_str(),
            "usable",
            "{}: {}",
            report.model,
            report.reason
        );
    }
}

#[test]
fn sources_record_a_200_for_every_article_and_archive() {
    let sources = sources();
    assert!(sources.len() >= EXPECTED.len());
    assert_eq!(
        sources.iter().filter(|s| s.verdict == "usable").count(),
        EXPECTED.len()
    );
    for source in sources {
        assert_eq!(source.article_status, 200, "{} article", source.model);
        assert_eq!(source.download_status, 200, "{} archive", source.model);
    }
    // The rejected alternate still carries its provenance.
    let rejected: Vec<_> = sources.iter().filter(|s| s.verdict != "usable").collect();
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].vendor_id, "0x36b0");
    assert!(rejected[0].asset.is_none());
}

#[test]
fn broken_definitions_are_rejected() {
    let good = definitions()[0].json;
    assert!(via_registry::Definition::parse(good).is_ok());

    let out_of_bounds = r#"{"name":"x","vendorId":"0x342d","productId":"0xe489","matrix":{"rows":2,"cols":2},"layouts":{"keymap":[["0,0","2,0"]]}}"#;
    match via_registry::Definition::parse(out_of_bounds)
        .unwrap()
        .check(UsbId {
            vendor_id: 0x342d,
            product_id: 0xe489,
        }) {
        Err(Problem::PositionOutOfBounds { position, matrix }) => {
            assert_eq!((position.row, position.col), (2, 0));
            assert_eq!((matrix.rows, matrix.cols), (2, 2));
        }
        other => panic!("expected out-of-bounds, got {other:?}"),
    }

    let duplicated = r#"{"name":"x","vendorId":"0x342d","productId":"0xe489","matrix":{"rows":2,"cols":2},"layouts":{"keymap":[["0,0","0,0"]]}}"#;
    assert_eq!(
        via_registry::Definition::parse(duplicated)
            .unwrap()
            .check(UsbId {
                vendor_id: 0x342d,
                product_id: 0xe489
            }),
        Err(Problem::DuplicatePosition(via_registry::Position {
            row: 0,
            col: 0
        }))
    );

    let oversized_matrix = r#"{"name":"x","vendorId":"0x342d","productId":"0xe489","matrix":{"rows":17,"cols":2},"layouts":{"keymap":[["0,0"]]}}"#;
    assert!(matches!(
        via_registry::Definition::parse(oversized_matrix)
            .unwrap()
            .check(UsbId {
                vendor_id: 0x342d,
                product_id: 0xe489
            }),
        Err(Problem::Matrix { .. })
    ));

    let no_layout =
        r#"{"name":"x","vendorId":"0x342d","productId":"0xe489","matrix":{"rows":2,"cols":2}}"#;
    assert_eq!(
        via_registry::Definition::parse(no_layout).unwrap_err(),
        Problem::NoLayout
    );

    let empty_matrix = r#"{"vendorId":"0x342d","productId":"0xe489","matrix":{"rows":0,"cols":2},"layouts":{"keymap":[["0,0"]]}}"#;
    assert!(matches!(
        via_registry::Definition::parse(empty_matrix),
        Err(Problem::Matrix { .. })
    ));

    let mismatched = definitions()[0].parse().unwrap().check(UsbId {
        vendor_id: 0x342d,
        product_id: 0x0001,
    });
    assert!(matches!(mismatched, Err(Problem::UsbIdMismatch { .. })));
}

#[test]
fn export_binary_writes_the_vendor_json() {
    let binary = env!("CARGO_BIN_EXE_via-export");

    let listed = std::process::Command::new(binary)
        .arg("--list")
        .output()
        .expect("run via-export --list");
    assert!(listed.status.success());
    let listing = String::from_utf8(listed.stdout).expect("utf-8 listing");
    assert_eq!(listing.lines().count(), EXPECTED.len());

    let stdout = std::process::Command::new(binary)
        .arg("0x342d:0xe4d2")
        .output()
        .expect("run via-export");
    assert!(stdout.status.success());
    let exported: serde_json::Value =
        serde_json::from_slice(&stdout.stdout).expect("exported JSON parses");
    assert_eq!(exported["productId"], "0xe4d2");

    let path = std::env::temp_dir().join("via-registry-export-test.json");
    let file = std::process::Command::new(binary)
        .args(["Jade75", "--out"])
        .arg(&path)
        .output()
        .expect("run via-export --out");
    assert!(file.status.success());
    let written = std::fs::read_to_string(&path).expect("read exported file");
    assert!(written.contains("0xe4fe"));
    let _ = std::fs::remove_file(path);
}
