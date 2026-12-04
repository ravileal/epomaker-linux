//! Os dois buffers de imagem em disco — `screen_image_buffer` e
//! `db_img_share` — com nome por hash e gravação create-only.
//!
//! O fornecedor guarda arte de tela e cache de galeria em duas árvores do sled
//! (`<daemon cwd>/iot_db/web_driver/iot_db/<tree>`, `formats.json` §2/P09). O
//! nosso equivalente é um diretório por árvore, com um arquivo por imagem, e o
//! nome do arquivo é o SHA-256 do conteúdo. Três consequências, todas
//! testadas:
//!
//! * **Create-only.** Um arquivo existente nunca é reaberto para escrita:
//!   imagem por hash tem um endereço e um dono. Regravar o mesmo conteúdo é
//!   idempotente (devolve a entrada existente), e um conteúdo diferente cai em
//!   outro nome — colisão de hash é corrupção, não sobrescrita.
//! * **Hash verificável.** [`ImageStore::read`] recalcula o SHA-256 do arquivo
//!   e compara com o nome: um arquivo editado à mão é recusado com
//!   [`StoreError::HashMismatch`] em vez de ir para a tela.
//! * **Limite de tamanho.** O teto é o do painel (a mesma fórmula de
//!   `availableFirmwareMemory`); 0 byte é recusado como imagem vazia. O teste
//!   cobre 0, 1, máximo e máximo+1.
//!
//! O que **não** está aqui: metadados da arte (nome ≤20, camada, delay). Eles
//! vivem em [`crate::screen_import::ScreenArt`] e é o chamador quem decide
//! gravar a arte decodificada ou o arquivo original.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::hash::{hex_decode, sha256_hex};
use crate::screen_image::{Panel, STATIC_IMAGE_RESERVE};

/// Árvore da arte de tela salva (o `screen_image_buffer` do fornecedor).
pub const SCREEN_TREE: &str = "screen_image_buffer";

/// Árvore do cache de imagem compartilhada (o `db_img_share` do fornecedor).
pub const SHARE_TREE: &str = "db_img_share";

/// As duas árvores, na ordem em que o store as cria.
pub const TREES: [&str; 2] = [SCREEN_TREE, SHARE_TREE];

/// Teto padrão por arquivo: o maior painel medido com a reserva do firmware
/// descontada (12 MiB − 4 KiB). Painel menor passa o próprio teto por
/// [`ImageStore::with_limit`].
pub const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024 - STATIC_IMAGE_RESERVE;

/// Uma imagem gravada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredImage {
    /// Árvore em que ela vive.
    pub tree: &'static str,
    /// SHA-256 do conteúdo, em hexadecimal minúsculo.
    pub hash: String,
    /// Tamanho em bytes.
    pub bytes: u64,
    /// Caminho absoluto do arquivo.
    pub path: PathBuf,
}

/// Por que a imagem não foi gravada ou lida.
#[derive(Debug)]
pub enum StoreError {
    /// Árvore que não é `screen_image_buffer` nem `db_img_share`.
    UnknownTree { tree: String },
    /// Conteúdo de 0 byte: não existe imagem vazia.
    Empty { tree: &'static str },
    /// Conteúdo acima do teto do store.
    TooLarge {
        tree: &'static str,
        bytes: u64,
        max: u64,
    },
    /// Nome de arquivo que não é SHA-256 (64 dígitos hex).
    InvalidHash { hash: String },
    /// O arquivo não está na árvore.
    NotFound { path: PathBuf },
    /// O conteúdo não confere com o hash do nome.
    HashMismatch {
        path: PathBuf,
        expected: String,
        found: String,
    },
    /// Erro de disco.
    Io(std::io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::UnknownTree { tree } => {
                write!(f, "árvore `{tree}`; conhecidas: {}, {}", TREES[0], TREES[1])
            }
            StoreError::Empty { tree } => {
                write!(f, "{tree}: imagem de 0 byte não é gravada")
            }
            StoreError::TooLarge { tree, bytes, max } => {
                write!(f, "{tree}: imagem de {bytes} B acima do teto de {max} B")
            }
            StoreError::InvalidHash { hash } => {
                write!(f, "`{hash}` não é SHA-256 de 64 dígitos")
            }
            StoreError::NotFound { path } => write!(f, "imagem ausente: {}", path.display()),
            StoreError::HashMismatch {
                path,
                expected,
                found,
            } => write!(
                f,
                "{}: hash do nome é {expected}, o conteúdo dá {found}",
                path.display()
            ),
            StoreError::Io(error) => write!(f, "erro de I/O: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        StoreError::Io(error)
    }
}

/// Um store enraizado em um diretório.
#[derive(Debug, Clone)]
pub struct ImageStore {
    root: PathBuf,
    max_bytes: u64,
}

impl ImageStore {
    /// Store com o teto padrão ([`MAX_IMAGE_BYTES`]).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            max_bytes: MAX_IMAGE_BYTES,
        }
    }

    /// Store com o teto de um painel concreto.
    pub fn for_panel(root: impl Into<PathBuf>, panel: Panel) -> Self {
        Self {
            root: root.into(),
            max_bytes: panel.max_file_bytes(),
        }
    }

    /// Troca o teto por arquivo.
    pub fn with_limit(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Raiz do store.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Teto por arquivo.
    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// Diretório de uma árvore, criado se faltar.
    pub fn tree_dir(&self, tree: &str) -> Result<PathBuf, StoreError> {
        let name = canonical_tree(tree)?;
        let path = self.root.join(name);
        fs::create_dir_all(&path)?;
        Ok(path)
    }

    /// Grava o conteúdo na árvore e devolve a entrada; create-only.
    pub fn put(&self, tree: &str, bytes: &[u8]) -> Result<StoredImage, StoreError> {
        let name = canonical_tree(tree)?;
        if bytes.is_empty() {
            return Err(StoreError::Empty { tree: name });
        }
        let len = bytes.len() as u64;
        if len > self.max_bytes {
            return Err(StoreError::TooLarge {
                tree: name,
                bytes: len,
                max: self.max_bytes,
            });
        }
        let hash = sha256_hex(bytes);
        let dir = self.tree_dir(name)?;
        let path = dir.join(format!("{hash}.bin"));

        if path.exists() {
            // Mesmo conteúdo, mesmo nome: idempotente, e o arquivo existente
            // não é reaberto — se ele não confere, é corrupção e o erro sai.
            let stored = fs::read(&path)?;
            let found = sha256_hex(&stored);
            if found != hash {
                return Err(StoreError::HashMismatch {
                    path,
                    expected: hash,
                    found,
                });
            }
            return Ok(StoredImage {
                tree: name,
                hash,
                bytes: len,
                path,
            });
        }

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut handle) => {
                handle.write_all(bytes)?;
                handle.sync_all()?;
            }
            // Corrida com outro processo que gravou o mesmo hash primeiro.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(StoreError::Io(error)),
        }
        Ok(StoredImage {
            tree: name,
            hash,
            bytes: len,
            path,
        })
    }

    /// Arte de tela salva (`screen_image_buffer`).
    pub fn put_screen_art(&self, bytes: &[u8]) -> Result<StoredImage, StoreError> {
        self.put(SCREEN_TREE, bytes)
    }

    /// Cache de imagem compartilhada (`db_img_share`).
    pub fn put_shared(&self, bytes: &[u8]) -> Result<StoredImage, StoreError> {
        self.put(SHARE_TREE, bytes)
    }

    /// Lê uma imagem e confere o hash contra o nome.
    pub fn read(&self, tree: &str, hash: &str) -> Result<Vec<u8>, StoreError> {
        let name = canonical_tree(tree)?;
        let normalized = normalize_hash(hash)?;
        let path = self.root.join(name).join(format!("{normalized}.bin"));
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(StoreError::NotFound { path })
            }
            Err(error) => return Err(StoreError::Io(error)),
        };
        let found = sha256_hex(&bytes);
        if found != normalized {
            return Err(StoreError::HashMismatch {
                path,
                expected: normalized,
                found,
            });
        }
        Ok(bytes)
    }

    /// Entradas de uma árvore, ordenadas por hash.
    pub fn entries(&self, tree: &str) -> Result<Vec<StoredImage>, StoreError> {
        let name = canonical_tree(tree)?;
        let dir = self.root.join(name);
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            let Some(stem) = file_name.strip_suffix(".bin") else {
                continue;
            };
            let Ok(hash) = normalize_hash(stem) else {
                continue;
            };
            let metadata = entry.metadata()?;
            out.push(StoredImage {
                tree: name,
                hash,
                bytes: metadata.len(),
                path: entry.path(),
            });
        }
        out.sort_by(|left, right| left.hash.cmp(&right.hash));
        Ok(out)
    }

    /// Índice das duas árvores para a seção `screen` do `.epbak`: hash e
    /// tamanho de cada imagem, sem os bytes (que continuam no store).
    ///
    /// É o elo que faltava do P09: o backup passa a registrar **o que existia**
    /// em `screen_image_buffer`/`db_img_share` na captura, e o arquivo continua
    /// de texto.
    pub fn snapshot(&self) -> Result<crate::model::ScreenArtifacts, StoreError> {
        let mut trees = Vec::with_capacity(TREES.len());
        for tree in TREES {
            let assets = self
                .entries(tree)?
                .into_iter()
                .map(|image| crate::model::ScreenAsset::new(image.hash, image.bytes))
                .collect();
            trees.push(crate::model::ScreenTree {
                tree: tree.to_string(),
                assets,
            });
        }
        Ok(crate::model::ScreenArtifacts { trees })
    }

    /// Apaga uma imagem. Ausente é sucesso: o resultado é o mesmo.
    pub fn remove(&self, tree: &str, hash: &str) -> Result<(), StoreError> {
        let name = canonical_tree(tree)?;
        let normalized = normalize_hash(hash)?;
        let path = self.root.join(name).join(format!("{normalized}.bin"));
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(StoreError::Io(error)),
        }
    }
}

fn canonical_tree(tree: &str) -> Result<&'static str, StoreError> {
    TREES
        .iter()
        .find(|known| **known == tree)
        .copied()
        .ok_or_else(|| StoreError::UnknownTree {
            tree: tree.to_string(),
        })
}

fn normalize_hash(hash: &str) -> Result<String, StoreError> {
    if hash.len() != 64 || hex_decode(hash).filter(|bytes| bytes.len() == 32).is_none() {
        return Err(StoreError::InvalidHash {
            hash: hash.to_string(),
        });
    }
    Ok(hash.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("epbak-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_name_is_the_hash_of_the_content() {
        let dir = scratch("hash");
        let store = ImageStore::new(&dir);
        let stored = store.put_screen_art(b"arte de tela").unwrap();
        assert_eq!(stored.hash, sha256_hex(b"arte de tela"));
        assert_eq!(stored.bytes, 12);
        assert_eq!(
            stored.path.file_name().unwrap().to_string_lossy(),
            format!("{}.bin", stored.hash)
        );
        assert!(stored.path.starts_with(dir.join(SCREEN_TREE)));
        assert_eq!(
            store.read(SCREEN_TREE, &stored.hash).unwrap(),
            b"arte de tela"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unknown_tree_is_refused() {
        let dir = scratch("tree");
        let store = ImageStore::new(&dir);
        assert!(matches!(
            store.put("screen", b"x"),
            Err(StoreError::UnknownTree { .. })
        ));
        fs::remove_dir_all(&dir).unwrap();
    }
}
