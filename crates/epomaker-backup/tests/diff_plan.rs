//! Diff e plano de restauração sobre o fixture dourado: mudanças semânticas,
//! ordem segura e idempotência.

use epomaker_backup::model::{DeviceIdentity, LayerKind, MacroSlot, ProtocolVariant};
use epomaker_backup::{
    decode, diff, is_safe_order, plan_restore, summarize, Change, ChangeKind, Op, RestorePolicy,
    Slot,
};

const GOLDEN: &str = include_str!("data/golden-v1.epobackup");

fn golden() -> epomaker_backup::BackupFile {
    decode(GOLDEN).expect("fixture dourado")
}

/// Três mudanças de conteúdo + troca de perfil ativo, sem tocar na identidade.
fn mutated() -> epomaker_backup::BackupFile {
    let mut file = golden();
    file.set_slot(0, LayerKind::Base, 3, Slot::from_hid(0x05))
        .unwrap();
    file.macros[0] =
        MacroSlot::from_bytes(0, &[0x01, 0x00, 0x05, 0x81, 0x05, 0x28, 0x00, 0x00]).unwrap();
    file.lighting
        .iter_mut()
        .find(|entry| entry.effect == 2)
        .unwrap()
        .state
        .brightness = 5;
    file.active_profile = 1;
    file
}

#[test]
fn diff_reports_exactly_the_semantic_mutations() {
    let changes = diff(&golden(), &mutated());
    assert_eq!(changes.len(), 3, "{changes:#?}");

    assert_eq!(
        changes[0],
        Change::Slot {
            profile: 0,
            layer: LayerKind::Base,
            index: 3,
            from: Slot::from_hid(0x04),
            to: Slot::from_hid(0x05),
        }
    );
    assert!(matches!(
        &changes[1],
        Change::Macro { index: 0, from: Some(from), to: Some(to) }
            if from == "0100048104280581050000000000" && to == "0100058105280000"
    ));
    assert!(matches!(
        &changes[2],
        Change::Lighting { profile: 0, effect: 2, from: Some(from), to: Some(to) }
            if from.state.brightness == 3 && to.state.brightness == 5
    ));

    let summary = summarize(&changes);
    assert_eq!(summary.total, 3);
    assert_eq!(summary.slots, 1);
    assert_eq!(summary.macros, 1);
    assert_eq!(summary.lighting, 1);
    assert!(!summary.identity);
    assert!(!summary.firmware);
    assert_eq!(epomaker_backup::DiffSummary::of(&changes), summary);
}

#[test]
fn diff_order_is_stable_and_grouped_by_kind() {
    let a = golden();
    let b = mutated();
    let first = diff(&a, &b);
    let second = diff(&a, &b);
    assert_eq!(first, second, "mesma entrada, mesma sequência");

    // Identity/Firmware primeiro, depois slot, macro, iluminação.
    let kinds: Vec<ChangeKind> = first.iter().map(Change::kind).collect();
    let mut sorted = kinds.clone();
    sorted.sort();
    assert_eq!(kinds, sorted);
}

#[test]
fn identity_change_is_reported_first_and_firmware_separately() {
    let current = golden();
    let mut desired = golden();
    desired.device = DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        ProtocolVariant::RoyuanGen2,
    )
    .with_firmware("v1.10");
    let changes = diff(&current, &desired);
    assert_eq!(changes[0].kind(), ChangeKind::Identity);
    assert_eq!(changes[1].kind(), ChangeKind::Firmware);
    let summary = summarize(&changes);
    assert!(summary.identity && summary.firmware);
    assert_eq!(summary.total, 2, "só identidade/firmware, nada de conteúdo");
}

#[test]
fn plan_contains_only_what_is_needed_in_safe_order() {
    let current = golden();
    let desired = mutated();
    let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();

    assert!(is_safe_order(&ops));
    assert_eq!(
        ops,
        vec![
            Op::SetSlot {
                profile: 0,
                layer: LayerKind::Base,
                index: 3,
                slot: Slot::from_hid(0x05),
            },
            Op::SetMacro {
                index: 0,
                blob: "0100058105280000".to_string(),
            },
            Op::SetLighting {
                profile: 0,
                effect: 2,
                active: false,
                state: desired.lighting_state(0, 2).copied().unwrap(),
            },
            Op::Commit { profile: 1 },
        ]
    );
}

#[test]
fn planning_twice_gives_the_same_plan_and_a_restored_board_needs_nothing() {
    let current = golden();
    let desired = mutated();
    let first = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    let second = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    assert_eq!(first, second);

    let mut restored = current.clone();
    for op in &first {
        op.apply(&mut restored).unwrap();
    }
    assert_eq!(
        plan_restore(&restored, &desired, &RestorePolicy::strict()).unwrap(),
        Vec::new(),
        "planejar contra o estado desejado de novo tem de dar zero operações"
    );
    assert!(restored.same_content(&desired));
}

#[test]
fn planning_against_the_desired_state_twice_yields_zero_ops() {
    let desired = mutated();
    assert_eq!(
        plan_restore(&desired, &desired, &RestorePolicy::strict()).unwrap(),
        Vec::new()
    );
    // E o mesmo depois de aplicar o plano duas vezes (aplicação é idempotente).
    let mut restored = golden();
    let ops = plan_restore(&golden(), &desired, &RestorePolicy::strict()).unwrap();
    for op in &ops {
        op.apply(&mut restored).unwrap();
    }
    for op in &ops {
        op.apply(&mut restored).unwrap();
    }
    assert_eq!(
        plan_restore(&restored, &desired, &RestorePolicy::strict()).unwrap(),
        Vec::new()
    );
}

#[test]
fn a_big_layer_delta_becomes_one_layer_write() {
    let current = golden();
    let mut desired = golden();
    for index in 10..60 {
        desired
            .set_slot(0, LayerKind::Fn, index, Slot::from_hid(0x2A))
            .unwrap();
    }
    let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    assert!(is_safe_order(&ops));

    let layer_writes: Vec<&Op> = ops
        .iter()
        .filter(|op| matches!(op, Op::WriteLayer { .. }))
        .collect();
    assert_eq!(layer_writes.len(), 1);
    assert!(matches!(
        layer_writes[0],
        Op::WriteLayer {
            profile: 0,
            layer: LayerKind::Fn,
            slots,
        } if slots.len() == 128 && slots[10] == Slot::from_hid(0x2A)
    ));
    assert!(
        !ops.iter().any(|op| matches!(
            op,
            Op::SetSlot {
                layer: LayerKind::Fn,
                ..
            }
        )),
        "camada reescrita em bloco não emite escrita de slot"
    );
    assert_eq!(ops.last(), Some(&Op::Commit { profile: 0 }));

    let mut restored = current.clone();
    for op in &ops {
        op.apply(&mut restored).unwrap();
    }
    assert!(plan_restore(&restored, &desired, &RestorePolicy::strict())
        .unwrap()
        .is_empty());
}

#[test]
fn switching_only_the_active_profile_needs_only_a_commit() {
    let current = golden();
    let mut desired = golden();
    desired.active_profile = 1;
    let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    assert_eq!(ops, vec![Op::Commit { profile: 1 }]);
    assert!(diff(&current, &desired).is_empty());
    let mut restored = current.clone();
    ops[0].apply(&mut restored).unwrap();
    assert!(plan_restore(&restored, &desired, &RestorePolicy::strict())
        .unwrap()
        .is_empty());
}

#[test]
fn commit_is_absent_when_there_is_nothing_to_write() {
    let current = golden();
    let mut later = golden();
    later.captured_at += 600;
    assert!(plan_restore(&current, &later, &RestorePolicy::strict())
        .unwrap()
        .is_empty());
}

#[test]
fn activating_an_effect_is_the_last_lighting_op() {
    let current = golden();
    let mut desired = golden();
    // Troca o efeito aceso do perfil 0 e muda os parâmetros do outro.
    for entry in &mut desired.lighting {
        entry.active = entry.effect == 2;
        if entry.effect == 1 {
            entry.state.brightness = 1;
        }
    }
    let ops = plan_restore(&current, &desired, &RestorePolicy::strict()).unwrap();
    assert!(is_safe_order(&ops));
    let lighting: Vec<&Op> = ops
        .iter()
        .filter(|op| op.phase() == epomaker_backup::plan::phase::LIGHTING)
        .collect();
    assert_eq!(lighting.len(), 2);
    assert!(matches!(
        lighting.last(),
        Some(Op::SetLighting {
            effect: 2,
            active: true,
            ..
        })
    ));
    assert_eq!(ops.last(), Some(&Op::Commit { profile: 0 }));
}

#[test]
fn describe_lines_are_human_readable_for_every_op_kind() {
    let ops = plan_restore(&golden(), &mutated(), &RestorePolicy::strict()).unwrap();
    let variant = golden().device.variant;
    for op in &ops {
        let line = op.describe(variant);
        assert!(!line.is_empty());
    }
    assert!(ops[0].describe(variant).contains("slot 3"));
    assert!(ops.last().unwrap().describe(variant).contains("commit"));
}
