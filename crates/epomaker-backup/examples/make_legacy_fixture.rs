//! Gera `tests/data/legacy-v0.epobackup`, o fixture da geração anterior.
//!
//! O crate **lê** v0 mas não escreve v0; por isso o fixture é montado à mão
//! aqui, com o mesmo enquadramento (`frame(0, body)`), e o teste de migração
//! confere que a leitura produz exatamente o conteúdo esperado.
//!
//! O que caracteriza a v0: um perfil só, slots como inteiros de 32 bits
//! little-endian, macros como arrays de bytes, iluminação única, sem firmware e
//! sem hash por seção.

use epomaker_backup::model::{LayerKind, SLOTS_PER_LAYER};
use epomaker_backup::Slot;
use serde_json::json;

fn layer_words(bindings: &[(usize, Slot)]) -> Vec<u32> {
    let mut words = vec![0u32; SLOTS_PER_LAYER];
    for (index, slot) in bindings {
        words[*index] = u32::from_le_bytes(slot.bytes());
    }
    words
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = layer_words(&[
        (0, Slot::from_hid(0x29)),
        (1, Slot::from_hid(0x1E)),
        (3, Slot::from_hid(0x04)),
        (
            12,
            Slot::from_royuan(royuan_codec::KeySlot::Macro {
                mode: royuan_codec::MacroMode::Repeat,
                index: 0,
            }),
        ),
        (
            127,
            Slot::from_royuan(royuan_codec::KeySlot::Special(royuan_codec::Special::Fn)),
        ),
    ]);
    let fnn = layer_words(&[
        (3, Slot::from_hid(0x50)),
        (4, Slot::from_hid(0x51)),
        (
            127,
            Slot::from_royuan(royuan_codec::KeySlot::Special(royuan_codec::Special::Fn)),
        ),
    ]);
    assert_eq!(base.len(), SLOTS_PER_LAYER);
    assert_eq!(fnn.len(), SLOTS_PER_LAYER);

    let body = serde_json::to_string_pretty(&json!({
        "schema_version": 0,
        "captured_at": 1_690_000_000u64,
        "device": {
            "vendor_id": 0x3151,
            "product_id": 0x5038,
            "model": "EPOMAKER HE108",
            "variant": "royuan-yc500",
        },
        "layers": [
            { "kind": LayerKind::Base.as_str(), "slots": base },
            { "kind": LayerKind::Fn.as_str(), "slots": fnn },
        ],
        "macros": [[1u8, 0, 4, 129, 5, 0, 40, 0, 0]],
        "lighting": {
            "mode": 1,
            "speed": 2,
            "brightness": 4,
            "option": 0,
            "flags": 7,
            "color": [255, 0, 0],
        },
    }))?;

    let text = epomaker_backup::container::frame(0, &body);
    let path = format!(
        "{}/tests/data/legacy-v0.epobackup",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::write(&path, &text)?;

    // Sanidade: a leitura migra para v1 e sela os hashes.
    let migrated = epomaker_backup::decode(&text)?;
    assert_eq!(migrated.schema_version, 1);
    migrated.verify_integrity()?;

    println!("{path}: {} bytes, migra para v1", text.len());
    Ok(())
}
