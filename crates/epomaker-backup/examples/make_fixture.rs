//! Gera `tests/data/golden-v1.epobackup`, o fixture dourado do formato.
//!
//! Rode com `cargo run --example make_fixture` quando — e só quando — o formato
//! mudar de propósito. A saída é determinística (timestamp fixo, ordem canônica,
//! sem aleatoriedade), então regerar sem mudança de formato produz o mesmo
//! arquivo byte a byte, e o teste de golden falha se isso deixar de valer.

use epomaker_backup::model::{
    BackupFile, DeviceIdentity, LayerKind, LightingEntry, LightingState, MacroSlot, ProtocolVariant,
};
use epomaker_backup::Slot;

fn main() -> epomaker_backup::Result<()> {
    use royuan_codec::{KeySlot, MacroMode, MacroStep, Special};

    let mut file = BackupFile::new(
        DeviceIdentity::new(
            0x3151,
            0x5038,
            "EPOMAKER HE108",
            ProtocolVariant::RoyuanYc500,
        )
        .with_firmware("v1.04"),
    )
    .with_timestamp(1_730_000_000);

    // --- perfil 0: base, um teclado ANSI plausível ------------------------
    let base = [
        (0usize, KeySlot::Hid { usage: 0x29 }),    // Esc
        (1, KeySlot::Hid { usage: 0x1E }),         // 1
        (2, KeySlot::Hid { usage: 0x1F }),         // 2
        (3, KeySlot::Hid { usage: 0x04 }),         // A
        (4, KeySlot::Hid { usage: 0x05 }),         // B
        (5, KeySlot::Hid { usage: 0x06 }),         // C
        (10, KeySlot::Consumer { usage: 0x00E9 }), // Volume +
        (
            12,
            KeySlot::Macro {
                mode: MacroMode::Repeat,
                index: 0,
            },
        ),
        (24, KeySlot::Hid { usage: 0x28 }),   // Enter
        (26, KeySlot::Hid { usage: 0x2C }),   // Space
        (127, KeySlot::Special(Special::Fn)), // a tecla Fn do HE108
    ];
    for (index, slot) in base {
        file.set_slot(0, LayerKind::Base, index, Slot::from_royuan(slot))?;
    }

    // --- perfil 0: camada Fn ---------------------------------------------
    let fnn = [
        (0usize, KeySlot::Hid { usage: 0x35 }), // `
        (1, KeySlot::Hid { usage: 0x3A }),      // F1
        (2, KeySlot::Hid { usage: 0x3B }),      // F2
        (3, KeySlot::Hid { usage: 0x50 }),      // seta esquerda
        (4, KeySlot::Hid { usage: 0x51 }),      // seta baixo
        (5, KeySlot::Hid { usage: 0x52 }),      // seta cima
        (6, KeySlot::Hid { usage: 0x4F }),      // seta direita
        (127, KeySlot::Special(Special::Fn)),
    ];
    for (index, slot) in fnn {
        file.set_slot(0, LayerKind::Fn, index, Slot::from_royuan(slot))?;
    }

    // --- perfil 1: um layout alternativo, poucas teclas -------------------
    for (index, slot) in [
        (0usize, KeySlot::Hid { usage: 0x29 }),
        (3, KeySlot::Hid { usage: 0x14 }), // Q
        (4, KeySlot::Hid { usage: 0x1A }), // W
        (5, KeySlot::Hid { usage: 0x08 }), // E
    ] {
        file.set_slot(1, LayerKind::Base, index, Slot::from_royuan(slot))?;
    }

    // --- macros: blob opaco, gerado pelo codec só para ser plausível ------
    let macro_blob = royuan_codec::Macro::new(
        1,
        vec![
            MacroStep::Key {
                code: 0x04,
                down: true,
                delay_ms: 1,
            },
            MacroStep::Key {
                code: 0x04,
                down: false,
                delay_ms: 40,
            },
            MacroStep::Key {
                code: 0x05,
                down: true,
                delay_ms: 1,
            },
            MacroStep::Key {
                code: 0x05,
                down: false,
                delay_ms: 0,
            },
        ],
    )
    .encode();
    file.macros.push(MacroSlot::from_bytes(0, &macro_blob)?);

    // --- iluminação: dois efeitos no perfil 0, o estático aceso -----------
    file.lighting
        .push(LightingEntry::new(0, 1, LightingState::new(1, 0, 4, [0xFF, 0x00, 0x00])).active());
    file.lighting.push(LightingEntry::new(
        0,
        2,
        LightingState::new(2, 2, 3, [0x00, 0x00, 0xFF]),
    ));

    file.validate()?;
    let text = epomaker_backup::encode(&file)?;
    let path = format!(
        "{}/tests/data/golden-v1.epobackup",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::write(&path, &text)?;

    // Prova de que o arquivo gravado lê de volta igual ao que foi escrito.
    let back = epomaker_backup::decode(&text)?;
    assert!(back.same_content(&file), "fixture não fecha o ciclo");

    println!("{path}: {} bytes", text.len());
    println!(
        "hash do arquivo: {}",
        text[text.rfind("SHA256 ").unwrap() + 7..].trim()
    );
    Ok(())
}
