//! Os dois buffers de imagem em disco: create-only, nome por hash e o limite
//! de tamanho nos quatro pontos (0, 1, máximo, máximo+1).

use std::fs;
use std::path::PathBuf;

use epomaker_backup::image_store::{ImageStore, StoreError, MAX_IMAGE_BYTES};
use epomaker_backup::screen_image::MEASURED_PANELS;
use epomaker_backup::{SCREEN_TREE, SHARE_TREE};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("epbak-images-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_two_vendor_trees_exist_and_nothing_else_is_writable() {
    let dir = scratch("trees");
    let store = ImageStore::new(&dir);
    store.put_screen_art(b"arte").unwrap();
    store.put_shared(b"galeria").unwrap();
    assert!(dir.join(SCREEN_TREE).is_dir());
    assert!(dir.join(SHARE_TREE).is_dir());
    assert!(matches!(
        store.put("screen", b"x"),
        Err(StoreError::UnknownTree { .. })
    ));
    assert_eq!(store.entries(SCREEN_TREE).unwrap().len(), 1);
    assert_eq!(store.entries(SHARE_TREE).unwrap().len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bytes_zero_one_max_and_max_plus_one() {
    let dir = scratch("limits");
    let max = 1024u64;
    let store = ImageStore::new(&dir).with_limit(max);
    assert_eq!(store.max_bytes(), max);

    assert!(matches!(
        store.put_screen_art(&[]),
        Err(StoreError::Empty { .. })
    ));
    let one = store.put_screen_art(&[0x42]).unwrap();
    assert_eq!(one.bytes, 1);
    let at_max = store.put_screen_art(&vec![0x11; max as usize]).unwrap();
    assert_eq!(at_max.bytes, max);
    match store.put_screen_art(&vec![0x22; max as usize + 1]) {
        Err(StoreError::TooLarge {
            bytes, max: limit, ..
        }) => {
            assert_eq!(bytes, max + 1);
            assert_eq!(limit, max);
        }
        other => panic!("esperava TooLarge, veio {other:?}"),
    }
    // Nada do que foi recusado chegou ao disco.
    assert_eq!(store.entries(SCREEN_TREE).unwrap().len(), 2);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_default_limit_is_the_largest_measured_panel() {
    assert_eq!(MAX_IMAGE_BYTES, 12 * 1024 * 1024 - 4096);
    let store = ImageStore::for_panel(
        std::env::temp_dir().join("epbak-unused"),
        MEASURED_PANELS[4],
    );
    assert_eq!(store.max_bytes(), 16 * 1024 * 1024 - 4096);
}

#[test]
fn the_name_is_the_hash_and_a_second_store_is_idempotent() {
    let dir = scratch("idempotent");
    let store = ImageStore::new(&dir);
    let first = store.put_screen_art(b"quadro 1").unwrap();
    let path = first.path.clone();
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    let second = store.put_screen_art(b"quadro 1").unwrap();
    assert_eq!(first, second, "mesmo conteúdo, mesma entrada");
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        stamp,
        "não reescreveu"
    );
    assert_eq!(
        first.path.file_name().unwrap().to_string_lossy(),
        format!("{}.bin", first.hash)
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn create_only_never_overwrites_a_tampered_file() {
    let dir = scratch("tamper");
    let store = ImageStore::new(&dir);
    let stored = store.put_screen_art(b"original").unwrap();
    fs::write(&stored.path, b"editado").unwrap();

    // Regravar o mesmo conteúdo encontra o arquivo existente e vê que ele não
    // confere: erro, e o arquivo continua como estava.
    match store.put_screen_art(b"original") {
        Err(StoreError::HashMismatch {
            expected, found, ..
        }) => {
            assert_eq!(expected, stored.hash);
            assert_eq!(found, epomaker_backup::hash::sha256_hex(b"editado"));
        }
        other => panic!("esperava HashMismatch, veio {other:?}"),
    }
    assert_eq!(fs::read(&stored.path).unwrap(), b"editado");

    // A leitura também confere o hash contra o nome.
    assert!(matches!(
        store.read(SCREEN_TREE, &stored.hash),
        Err(StoreError::HashMismatch { .. })
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_invalid_hash_name_is_refused_before_touching_the_disk() {
    let dir = scratch("badhash");
    let store = ImageStore::new(&dir);
    assert!(matches!(
        store.read(SCREEN_TREE, "nao-e-hash"),
        Err(StoreError::InvalidHash { .. })
    ));
    assert!(matches!(
        store.read(SCREEN_TREE, &"a".repeat(64)),
        Err(StoreError::NotFound { .. })
    ));
    // Remover o que não existe é sucesso.
    store.remove(SCREEN_TREE, &"a".repeat(64)).unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_snapshot_indexes_both_trees_for_the_backup_section() {
    let dir = scratch("snapshot");
    let store = ImageStore::new(&dir);
    let art = store.put_screen_art(b"arte de tela").unwrap();
    let shared = store.put_shared(b"cache da galeria").unwrap();

    let snapshot = store.snapshot().unwrap();
    let screen = snapshot.tree(SCREEN_TREE).expect("árvore de arte");
    assert_eq!(screen.assets.len(), 1);
    assert_eq!(screen.assets[0].hash, art.hash);
    assert_eq!(screen.assets[0].bytes, art.bytes);
    let share = snapshot.tree(SHARE_TREE).expect("árvore de cache");
    assert_eq!(share.assets.len(), 1);
    assert_eq!(share.assets[0].hash, shared.hash);

    // O índice entra no `.epbak` e volta com hash de seção próprio.
    let mut file = epomaker_backup::BackupFile::new(epomaker_backup::DeviceIdentity::new(
        0x3151,
        0x5038,
        "EPOMAKER HE108",
        epomaker_backup::ProtocolVariant::RoyuanYc500,
    ));
    file.screen = Some(snapshot);
    let text = epomaker_backup::encode(&file).unwrap();
    let back = epomaker_backup::decode(&text).unwrap();
    assert!(back.screen_asset(SCREEN_TREE, &art.hash).is_some());
    assert!(back.screen_asset(SHARE_TREE, &shared.hash).is_some());
    assert!(back.integrity.get("screen").is_some());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn remove_takes_only_the_named_image() {
    let dir = scratch("remove");
    let store = ImageStore::new(&dir);
    let keep = store.put_shared(b"fica").unwrap();
    let drop = store.put_shared(b"sai").unwrap();
    store.remove(SHARE_TREE, &drop.hash).unwrap();
    let entries = store.entries(SHARE_TREE).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].hash, keep.hash);
    // Bytes fora do padrão <hash>.bin são ignorados pela listagem.
    fs::write(dir.join(SHARE_TREE).join("LEIAME.txt"), b"x").unwrap();
    assert_eq!(store.entries(SHARE_TREE).unwrap().len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}
