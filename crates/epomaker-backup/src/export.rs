//! Exportação do nosso container em três recortes: backup inteiro, perfil
//! único e só macros.
//!
//! O arquivo continua sendo `.epbak` — mesmo enquadramento, mesmo hash de
//! arquivo, mesmos hashes de seção —, então quem lê não precisa de um segundo
//! leitor. O que muda é o campo `scope`, que diz **o que o arquivo carrega**:
//!
//! | `scope` | perfis | macros | iluminação |
//! |---|---|---|---|
//! | `full` (omitido) | todos | todas | todas |
//! | `profile N` | só o N | nenhuma | só do N |
//! | `macros` | nenhum | todas | nenhuma |
//!
//! Duas decisões que os testes travam:
//!
//! * **Hash.** O recorte é selado como qualquer backup: o SHA-256 do corpo e os
//!   hashes de seção são recalculados sobre o conteúdo exportado, não copiados
//!   do original. Um corte manual (`jq`, editor) invalida o arquivo.
//! * **Create-only.** [`write_create_new`] usa `create_new`, então gravar por
//!   cima de um backup existente falha com [`Error::AlreadyExists`] em vez de
//!   apagar a única cópia. Quem quiser sobrescrever apaga antes, de propósito.
//!
//! Restaurar um recorte é recusado por [`crate::plan::plan_restore`]: um
//! arquivo `macros` aplicado como se fosse completo trataria "perfil ausente"
//! como "perfil vazio" e apagaria o keymap.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use crate::container::encode;
use crate::error::{Error, Result};
use crate::model::{BackupFile, ExportScope};

/// Serializa `file` com o recorte pedido.
///
/// `scope == Full` devolve exatamente o que [`encode`] devolve.
pub fn export(file: &BackupFile, scope: ExportScope) -> Result<String> {
    let cropped = match scope {
        ExportScope::Full => file.clone(),
        ExportScope::MacrosOnly => without_keymap(file),
        ExportScope::Profile(index) => single_profile(file, index)?,
    };
    encode(&cropped)
}

/// Backup inteiro, com hash.
pub fn export_all(file: &BackupFile) -> Result<String> {
    export(file, ExportScope::Full)
}

/// Só um perfil: o perfil pedido, a iluminação dele e nenhuma macro.
///
/// Macros ficam de fora de propósito — elas são globais ao teclado, não do
/// perfil, e um arquivo de perfil que as carregasse daria a impressão de que
/// restaurá-lo trocaria as macros junto.
pub fn export_profile(file: &BackupFile, index: u8) -> Result<String> {
    export(file, ExportScope::Profile(index))
}

/// Só as macros: sem perfis, sem iluminação.
pub fn export_macros(file: &BackupFile) -> Result<String> {
    export(file, ExportScope::MacrosOnly)
}

/// Grava um texto de exportação sem nunca sobrescrever.
///
/// `create_new` é atômico no sistema de arquivos: se o caminho existe (mesmo
/// como link simbólico), a abertura falha e nada é escrito.
pub fn write_create_new(path: impl AsRef<Path>, text: &str) -> Result<()> {
    let path = path.as_ref();
    let mut handle = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                Error::AlreadyExists {
                    path: path.display().to_string(),
                }
            } else {
                Error::Io(error)
            }
        })?;
    handle.write_all(text.as_bytes())?;
    handle.sync_all()?;
    Ok(())
}

/// Exporta e grava em um passo, create-only.
pub fn write_export(path: impl AsRef<Path>, file: &BackupFile, scope: ExportScope) -> Result<()> {
    let text = export(file, scope)?;
    write_create_new(path, &text)
}

fn without_keymap(file: &BackupFile) -> BackupFile {
    let mut out = file.clone();
    out.scope = ExportScope::MacrosOnly;
    out.profiles.clear();
    out.lighting.clear();
    out.active_profile = 0;
    // Macros e o índice nome→slot viajam juntos; o resto não é macro.
    out.magnetic = None;
    out.screen = None;
    out
}

fn single_profile(file: &BackupFile, index: u8) -> Result<BackupFile> {
    let profile = file
        .profile(index)
        .cloned()
        .ok_or(Error::ProfileMissing(index))?;
    let mut out = file.clone();
    out.scope = ExportScope::Profile(index);
    out.active_profile = index;
    out.profiles = vec![profile];
    out.lighting.retain(|entry| entry.profile == index);
    out.macros.clear();
    out.macro_names = None;
    if let Some(magnetic) = &mut out.magnetic {
        magnetic.profiles.retain(|entry| entry.profile == index);
    }
    out.screen = None;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceIdentity, LayerKind, ProtocolVariant};
    use crate::slot::Slot;

    fn board() -> BackupFile {
        let mut file = BackupFile::new(DeviceIdentity::new(
            0x3151,
            0x5038,
            "EPOMAKER HE108",
            ProtocolVariant::RoyuanYc500,
        ));
        file.set_slot(0, LayerKind::Base, 0, Slot::from_hid(0x04))
            .unwrap();
        file.set_slot(1, LayerKind::Base, 0, Slot::from_hid(0x05))
            .unwrap();
        file.macros.push(
            crate::model::MacroSlot::from_bytes(
                0,
                &[0x01, 0x00, 0x04, 0x81, 0x04, 0x28, 0x00, 0x00],
            )
            .unwrap(),
        );
        file
    }

    #[test]
    fn the_full_export_is_the_plain_container() {
        let file = board();
        assert_eq!(export_all(&file).unwrap(), encode(&file).unwrap());
    }

    #[test]
    fn a_profile_export_keeps_only_that_profile() {
        let text = export_profile(&board(), 1).unwrap();
        assert!(text.contains("\"profile\": 1"));
        let back = crate::decode(&text).unwrap();
        assert_eq!(back.scope, ExportScope::Profile(1));
        assert_eq!(back.profiles.len(), 1);
        assert_eq!(back.profiles[0].index, 1);
        assert_eq!(back.active_profile, 1);
        assert!(back.macros.is_empty());
        assert_eq!(back.slot(1, LayerKind::Base, 0), Some(Slot::from_hid(0x05)));
    }

    #[test]
    fn a_macros_export_has_no_profiles_and_no_lighting() {
        let back = crate::decode(&export_macros(&board()).unwrap()).unwrap();
        assert_eq!(back.scope, ExportScope::MacrosOnly);
        assert!(back.profiles.is_empty());
        assert!(back.lighting.is_empty());
        assert_eq!(back.macros.len(), 1);
    }

    #[test]
    fn a_missing_profile_is_named() {
        assert!(matches!(
            export_profile(&board(), 5),
            Err(Error::ProfileMissing(5))
        ));
    }

    #[test]
    fn create_new_refuses_a_second_write() {
        let dir = std::env::temp_dir().join(format!("epbak-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("one.epbak");
        write_export(&path, &board(), ExportScope::Full).unwrap();
        let first = std::fs::read_to_string(&path).unwrap();
        assert!(matches!(
            write_export(&path, &board(), ExportScope::Full),
            Err(Error::AlreadyExists { .. })
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
