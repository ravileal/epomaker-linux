//! Persistência local do app: preferências, tabela de recuo, RT por
//! dispositivo, idioma e autostart.
//!
//! O fornecedor guarda isso em `localStorage` (chaves `DeviceGun_<deviceId>`,
//! `<deviceId>_RTStab_value`/`_RTStab_open`, e o punhado de chaves de
//! preferência), em dois arquivos (`main-language.json` e o marcador
//! `clickLanguage`) e numa entrada de autostart do sistema. Nada disso é
//! dado de teclado: é estado **da máquina**, e por isso não entra no `.epbak`
//! (que é retrato de uma placa). Este módulo dá o equivalente em disco, com
//! nomes e formatos explícitos:
//!
//! | item | fornecedor | aqui |
//! |---|---|---|
//! | P03 | `<id>_RTStab_value` + `<id>_RTStab_open` | dois arquivos de texto ao lado do dispositivo |
//! | P04 | `DeviceGun_<id>` | `DeviceGun_<id>.json` com a tabela de recuo |
//! | P05 | chaves de preferência soltas | `preferences.json` tipado, com chaves desconhecidas preservadas |
//! | P07 | `main-language.json` | mesmo nome, mesmo conteúdo |
//! | P08 | `clickLanguage` (arquivo vazio) | mesmo nome, mesma semântica |
//! | P12 | `setLoginItemSettings` | `autostart/epomaker.desktop` (XDG) |
//!
//! Duas regras que valem para tudo aqui:
//!
//! * **Gravação atômica.** Arquivos de configuração são reescritos
//!   (temporário + `rename`), porque um app que fecha no meio da gravação não
//!   pode deixar preferência pela metade. O que é create-only é a **marca** de
//!   idioma e o **buffer de imagem** ([`crate::image_store`]), não a
//!   configuração.
//! * **Chave de dispositivo validada.** O id vem do catálogo e vira nome de
//!   arquivo; `../` ou um id vazio seriam escrita fora da raiz, então são
//!   recusados com erro tipado antes de qualquer I/O.
//!
//! Limites que o fornecedor aplica e nós repetimos: RT de 0 a
//! [`MAX_RT_STAB_MS`] ms e um conjunto fechado de códigos de idioma
//! ([`LANGUAGE_CODES`]).

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Maior RT (rapid trigger) em ms que o firmware aceita.
pub const MAX_RT_STAB_MS: u8 = 125;

/// Maior número de projéteis numa tabela de recuo.
pub const MAX_GUN_BULLETS: usize = 32;

/// Códigos de idioma do fornecedor (`languageCode`), mais o `auto`.
pub const LANGUAGE_CODES: [&str; 15] = [
    "cn", "tw", "jp", "en", "kr", "ru", "vi", "pt", "th", "de", "fr", "sv", "it", "tr", "auto",
];

/// Nome do arquivo de preferências.
pub const PREFERENCES_FILE: &str = "preferences.json";
/// Nome do arquivo de idioma (`app.getPath('userData')/main-language.json`).
pub const LANGUAGE_FILE: &str = "main-language.json";
/// Nome do marcador de idioma já escolhido (`app.getAppPath()/clickLanguage`).
pub const LANGUAGE_MARKER: &str = "clickLanguage";
/// Entrada XDG de autostart.
pub const AUTOSTART_FILE: &str = "epomaker.desktop";
/// Subdiretório da configuração local por dispositivo (P03/P04).
pub const DEVICES_DIR: &str = "devices";

/// Preferências da máquina (P05), no lugar das chaves soltas do vendor.
///
/// Campos que o app não modela continuam valendo: [`Preferences::extra`]
/// guarda qualquer chave desconhecida do JSON, então gravar de novo não apaga
/// configuração de uma versão futura.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Preferences {
    /// Idioma salvo (`currentLanguage`/`cherryLanguageCode`), se houver.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Detectar idioma do sistema (`自动识别语言`).
    pub auto_language: bool,
    /// Esconder o cursor enquanto digita (`isAutoHide`).
    pub hide_cursor_when_typing: bool,
    /// Cor de fundo customizada (`CustomBackgroundColor`), `#RRGGBB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
    /// Desfoque do fundo (`CustomBackgroundBlur`), 0..=64 px.
    pub background_blur: u8,
    /// Espera do mouse em segundos (`mouse_待机时间`).
    pub mouse_standby_s: u16,
    /// Espera no Bluetooth (`mouse_蓝牙待机时间`).
    pub mouse_bt_standby_s: u16,
    /// Espera no receptor 2.4 GHz (`mouse_2.4G待机时间`).
    pub mouse_24g_standby_s: u16,
    /// Chaves do fornecedor que este app ainda não interpreta.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Tabela de recuo por dispositivo (P04, `DeviceGun_<deviceId>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GunTable {
    /// `deviceType.id` do catálogo.
    pub device: String,
    /// Ponto morto do topo (`<id>_topDead`).
    pub top_dead: u16,
    /// Recuo por projétil, na ordem de disparo.
    pub bullets: Vec<u16>,
}

impl GunTable {
    /// Tabela sem nenhum projétil (inválida até receber um).
    pub fn new(device: impl Into<String>, top_dead: u16) -> Self {
        Self {
            device: device.into(),
            top_dead,
            bullets: Vec::new(),
        }
    }

    /// Tabela com os valores de recuo.
    pub fn with_bullets(mut self, bullets: impl IntoIterator<Item = u16>) -> Self {
        self.bullets = bullets.into_iter().collect();
        self
    }
}

/// RT (rapid trigger) por dispositivo (P03).
///
/// Estado **da máquina**, não do backup: vive em
/// `devices/<id>.json` (ou nos dois arquivos `<id>_RTStab_value/_open` que o
/// fornecedor usa) e nunca é escrito no `.epbak`. A distinção importa porque o
/// mesmo arquivo de teclado restaurado em outra máquina não deve herdar um
/// ajuste de digitação de quem o gerou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RtStab {
    /// Valor em ms, 0..=[`MAX_RT_STAB_MS`].
    pub value_ms: u8,
    /// Se o estabilizador está ligado (`_RTStab_open`).
    pub open: bool,
}

impl RtStab {
    /// Valor com a chave ligada.
    pub fn new(value_ms: u8) -> Self {
        Self {
            value_ms,
            open: true,
        }
    }
}

/// Idioma escolhido (P07), no formato que o fornecedor grava.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguagePref {
    /// Um de [`LANGUAGE_CODES`].
    pub language_code: String,
    /// Instante ISO-8601 da escolha.
    pub updated_at: String,
}

/// Configuração local de **um** dispositivo: o RT (P03) e a tabela de recuo
/// (P04) no mesmo arquivo `devices/<id>.json`.
///
/// É a forma canônica de "chave local RTStab por device": o par existe na
/// configuração da máquina, ao lado do gun table, e o `.epbak` continua sendo
/// só retrato da placa. Chaves de uma versão futura sobrevivem em [`Self::extra`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeviceLocalConfig {
    /// `deviceType.id` do catálogo — a chave do arquivo.
    pub device: String,
    /// RT deste dispositivo, se já configurado nesta máquina.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rt_stab: Option<RtStab>,
    /// Tabela de recuo deste dispositivo, se configurada.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gun_table: Option<GunTable>,
    /// Chaves que este app ainda não interpreta.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl DeviceLocalConfig {
    /// Configuração vazia para um dispositivo.
    pub fn new(device: impl Into<String>) -> Self {
        Self {
            device: device.into(),
            ..Self::default()
        }
    }

    /// RT configurado, se houver.
    pub fn rt_stab(&self) -> Option<RtStab> {
        self.rt_stab
    }

    /// Define o RT (a validação de faixa acontece na gravação).
    pub fn with_rt_stab(mut self, stab: RtStab) -> Self {
        self.rt_stab = Some(stab);
        self
    }
}

/// Por que um estado local não foi gravado ou lido.
#[derive(Debug)]
pub enum LocalStateError {
    /// Identificador de dispositivo vazio, longo demais ou com caractere de
    /// caminho.
    InvalidDeviceKey { key: String },
    /// Tabela de recuo sem nenhum projétil.
    EmptyGunTable,
    /// Tabela de recuo acima de [`MAX_GUN_BULLETS`].
    TooManyBullets { bullets: usize, max: usize },
    /// RT acima de [`MAX_RT_STAB_MS`].
    RtStabOutOfRange { value: u8, max: u8 },
    /// Código de idioma fora de [`LANGUAGE_CODES`].
    UnknownLanguage { code: String },
    /// `updated_at` vazio (o fornecedor sempre grava um instante).
    MissingTimestamp,
    /// Executável de autostart vazio ou com quebra de linha.
    AutostartExec { detail: String },
    /// Erro de disco.
    Io(std::io::Error),
    /// JSON inválido no arquivo de estado.
    Json(serde_json::Error),
}

impl fmt::Display for LocalStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocalStateError::InvalidDeviceKey { key } => write!(
                f,
                "id de dispositivo `{key}` inválido: use letras, dígitos, `-`, `_` ou `.` (1 a 64)"
            ),
            LocalStateError::EmptyGunTable => {
                f.write_str("tabela de recuo sem projétil: falta pelo menos um valor")
            }
            LocalStateError::TooManyBullets { bullets, max } => {
                write!(
                    f,
                    "tabela de recuo com {bullets} projéteis > limite de {max}"
                )
            }
            LocalStateError::RtStabOutOfRange { value, max } => {
                write!(f, "RT de {value} ms fora de 0..={max}")
            }
            LocalStateError::UnknownLanguage { code } => write!(
                f,
                "idioma `{code}` desconhecido; aceitos: {}",
                LANGUAGE_CODES.join(", ")
            ),
            LocalStateError::MissingTimestamp => {
                f.write_str("`updated_at` vazio: o fornecedor grava o instante da escolha")
            }
            LocalStateError::AutostartExec { detail } => {
                write!(f, "Exec do autostart inválido: {detail}")
            }
            LocalStateError::Io(error) => write!(f, "erro de I/O: {error}"),
            LocalStateError::Json(error) => write!(f, "JSON inválido no estado local: {error}"),
        }
    }
}

impl std::error::Error for LocalStateError {}

impl From<std::io::Error> for LocalStateError {
    fn from(error: std::io::Error) -> Self {
        LocalStateError::Io(error)
    }
}

impl From<serde_json::Error> for LocalStateError {
    fn from(error: serde_json::Error) -> Self {
        LocalStateError::Json(error)
    }
}

/// Estado local enraizado em um diretório (por exemplo `~/.config/epomaker`).
#[derive(Debug, Clone)]
pub struct LocalState {
    root: PathBuf,
}

impl LocalState {
    /// Estado local sob `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Raiz onde os arquivos vivem.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Caminho do arquivo de preferências.
    pub fn preferences_path(&self) -> PathBuf {
        self.root.join(PREFERENCES_FILE)
    }

    /// Caminho do arquivo de idioma.
    pub fn language_path(&self) -> PathBuf {
        self.root.join(LANGUAGE_FILE)
    }

    /// Caminho do marcador de idioma escolhido.
    pub fn language_marker_path(&self) -> PathBuf {
        self.root.join(LANGUAGE_MARKER)
    }

    /// Caminho da tabela de recuo de um dispositivo.
    pub fn gun_table_path(&self, device: &str) -> Result<PathBuf, LocalStateError> {
        Ok(self
            .root
            .join(format!("DeviceGun_{}.json", device_key(device)?)))
    }

    /// Caminho do valor de RT de um dispositivo (`<id>_RTStab_value`).
    pub fn rt_stab_value_path(&self, device: &str) -> Result<PathBuf, LocalStateError> {
        Ok(self
            .root
            .join(format!("{}_RTStab_value", device_key(device)?)))
    }

    /// Caminho da chave de RT de um dispositivo (`<id>_RTStab_open`).
    pub fn rt_stab_open_path(&self, device: &str) -> Result<PathBuf, LocalStateError> {
        Ok(self
            .root
            .join(format!("{}_RTStab_open", device_key(device)?)))
    }

    /// Caminho da entrada de autostart.
    pub fn autostart_path(&self) -> PathBuf {
        self.root.join("autostart").join(AUTOSTART_FILE)
    }

    /// Caminho da configuração local de um dispositivo (`devices/<id>.json`).
    pub fn device_config_path(&self, device: &str) -> Result<PathBuf, LocalStateError> {
        Ok(self
            .root
            .join(DEVICES_DIR)
            .join(format!("{}.json", device_key(device)?)))
    }

    // -- P05: preferências -------------------------------------------------

    /// Lê as preferências; arquivo ausente devolve o padrão, não erro.
    pub fn load_preferences(&self) -> Result<Preferences, LocalStateError> {
        let path = self.preferences_path();
        match fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(Preferences::default())
            }
            Err(error) => Err(LocalStateError::Io(error)),
        }
    }

    /// Grava as preferências (atômico, sobrescreve).
    pub fn save_preferences(&self, preferences: &Preferences) -> Result<PathBuf, LocalStateError> {
        let path = self.preferences_path();
        write_json(&path, preferences)?;
        Ok(path)
    }

    // -- P04: tabela de recuo ----------------------------------------------

    /// Valida e grava a tabela de recuo de um dispositivo.
    pub fn save_gun_table(&self, table: &GunTable) -> Result<PathBuf, LocalStateError> {
        check_gun_table(table)?;
        let path = self.gun_table_path(&table.device)?;
        write_json(&path, table)?;
        Ok(path)
    }

    /// Lê a tabela de recuo; ausente devolve `None`.
    pub fn load_gun_table(&self, device: &str) -> Result<Option<GunTable>, LocalStateError> {
        let path = self.gun_table_path(device)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(LocalStateError::Io(error)),
        }
    }

    // -- P03: RT por dispositivo -------------------------------------------

    /// Valida e grava o par `<id>_RTStab_value` / `<id>_RTStab_open`.
    pub fn save_rt_stab(
        &self,
        device: &str,
        stab: RtStab,
    ) -> Result<(PathBuf, PathBuf), LocalStateError> {
        check_rt_stab(stab)?;
        let value_path = self.rt_stab_value_path(device)?;
        let open_path = self.rt_stab_open_path(device)?;
        write_text(&value_path, &stab.value_ms.to_string())?;
        write_text(&open_path, if stab.open { "1" } else { "0" })?;
        Ok((value_path, open_path))
    }

    /// Lê o par de RT; se nenhum dos dois existe, `None`.
    pub fn load_rt_stab(&self, device: &str) -> Result<Option<RtStab>, LocalStateError> {
        let value_path = self.rt_stab_value_path(device)?;
        let open_path = self.rt_stab_open_path(device)?;
        let value = match fs::read_to_string(&value_path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(LocalStateError::Io(error)),
        };
        let value_ms: u8 = value
            .trim()
            .parse()
            .map_err(|_| LocalStateError::RtStabOutOfRange {
                value: u8::MAX,
                max: MAX_RT_STAB_MS,
            })?;
        if value_ms > MAX_RT_STAB_MS {
            return Err(LocalStateError::RtStabOutOfRange {
                value: value_ms,
                max: MAX_RT_STAB_MS,
            });
        }
        let open = match fs::read_to_string(&open_path) {
            Ok(text) => text.trim() == "1",
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(error) => return Err(LocalStateError::Io(error)),
        };
        Ok(Some(RtStab { value_ms, open }))
    }

    // -- P03/P04 na configuração local por dispositivo ---------------------

    /// Grava a configuração local de um dispositivo em `devices/<id>.json`.
    ///
    /// É a chave local do RT ao lado da tabela de recuo: valida id, faixa do RT
    /// e a tabela antes de qualquer I/O, e grava atomicamente.
    pub fn save_device_config(
        &self,
        config: &DeviceLocalConfig,
    ) -> Result<PathBuf, LocalStateError> {
        let path = self.device_config_path(&config.device)?;
        if let Some(stab) = config.rt_stab {
            check_rt_stab(stab)?;
        }
        if let Some(table) = &config.gun_table {
            check_gun_table(table)?;
        }
        write_json(&path, config)?;
        Ok(path)
    }

    /// Lê a configuração local de um dispositivo; ausente devolve `None`.
    pub fn load_device_config(
        &self,
        device: &str,
    ) -> Result<Option<DeviceLocalConfig>, LocalStateError> {
        let path = self.device_config_path(device)?;
        match fs::read(&path) {
            Ok(bytes) => {
                let config: DeviceLocalConfig = serde_json::from_slice(&bytes)?;
                if config.device != device {
                    return Err(LocalStateError::InvalidDeviceKey {
                        key: config.device.clone(),
                    });
                }
                Ok(Some(config))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(LocalStateError::Io(error)),
        }
    }

    /// Grava o RT de um dispositivo na configuração local, preservando o
    /// restante do arquivo daquele device.
    pub fn save_device_rt_stab(
        &self,
        device: &str,
        stab: RtStab,
    ) -> Result<PathBuf, LocalStateError> {
        check_rt_stab(stab)?;
        let mut config = self
            .load_device_config(device)?
            .unwrap_or_else(|| DeviceLocalConfig::new(device));
        config.rt_stab = Some(stab);
        self.save_device_config(&config)
    }

    /// Lê o RT de um dispositivo da configuração local.
    pub fn load_device_rt_stab(
        &self,
        device: &str,
    ) -> Result<Option<RtStab>, LocalStateError> {
        Ok(self.load_device_config(device)?.and_then(|config| config.rt_stab))
    }

    // -- P07: idioma -------------------------------------------------------

    /// Valida e grava `main-language.json`.
    pub fn save_language(&self, language: &LanguagePref) -> Result<PathBuf, LocalStateError> {
        if language.updated_at.trim().is_empty() {
            return Err(LocalStateError::MissingTimestamp);
        }
        if !LANGUAGE_CODES.contains(&language.language_code.as_str()) {
            return Err(LocalStateError::UnknownLanguage {
                code: language.language_code.clone(),
            });
        }
        let path = self.language_path();
        write_json(&path, language)?;
        Ok(path)
    }

    /// Lê `main-language.json`; ausente devolve `None` (nunca escolhido).
    pub fn load_language(&self) -> Result<Option<LanguagePref>, LocalStateError> {
        let path = self.language_path();
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(LocalStateError::Io(error)),
        }
    }

    // -- P08: marcador de idioma escolhido ---------------------------------

    /// Cria o marcador vazio `clickLanguage`; já existir é sucesso.
    pub fn mark_language_chosen(&self) -> Result<PathBuf, LocalStateError> {
        let path = self.language_marker_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(handle) => {
                handle.sync_all()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(LocalStateError::Io(error)),
        }
        Ok(path)
    }

    /// `true` quando o marcador existe (o usuário já escolheu idioma).
    pub fn language_was_chosen(&self) -> bool {
        self.language_marker_path().is_file()
    }

    // -- P12: autostart ----------------------------------------------------

    /// Liga ou desliga o autostart, gerando/removendo a entrada XDG.
    pub fn set_autostart(
        &self,
        enabled: bool,
        exec: &str,
    ) -> Result<Option<PathBuf>, LocalStateError> {
        let path = self.autostart_path();
        if !enabled {
            match fs::remove_file(&path) {
                Ok(()) => return Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(LocalStateError::Io(error)),
            }
        }
        let exec = exec.trim();
        if exec.is_empty() || exec.contains(['\n', '\r']) {
            return Err(LocalStateError::AutostartExec {
                detail: "caminho vazio ou com quebra de linha".to_string(),
            });
        }
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=EPOMAKER\nComment=Configurador de teclado EPOMAKER\nExec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            quote_exec(exec)
        );
        write_text(&path, &entry)?;
        Ok(Some(path))
    }

    /// `true` quando a entrada de autostart existe e está habilitada.
    pub fn autostart_enabled(&self) -> bool {
        match fs::read_to_string(self.autostart_path()) {
            Ok(text) => text
                .lines()
                .any(|line| line.trim() == "X-GNOME-Autostart-enabled=true"),
            Err(_) => false,
        }
    }
}

/// `Exec` de `.desktop` é uma linha de shell: caminho com espaço vai entre
/// aspas duplas, com aspas escapadas.
fn quote_exec(exec: &str) -> String {
    if !exec.chars().any(|c| c.is_whitespace()) {
        return exec.to_string();
    }
    let escaped = exec.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn check_gun_table(table: &GunTable) -> Result<(), LocalStateError> {
    device_key(&table.device)?;
    if table.bullets.is_empty() {
        return Err(LocalStateError::EmptyGunTable);
    }
    if table.bullets.len() > MAX_GUN_BULLETS {
        return Err(LocalStateError::TooManyBullets {
            bullets: table.bullets.len(),
            max: MAX_GUN_BULLETS,
        });
    }
    Ok(())
}

fn check_rt_stab(stab: RtStab) -> Result<(), LocalStateError> {
    if stab.value_ms > MAX_RT_STAB_MS {
        return Err(LocalStateError::RtStabOutOfRange {
            value: stab.value_ms,
            max: MAX_RT_STAB_MS,
        });
    }
    Ok(())
}

/// Valida o id do dispositivo que vira nome de arquivo.
fn device_key(device: &str) -> Result<&str, LocalStateError> {
    let valid = !device.is_empty()
        && device.len() <= 64
        && device
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if valid && device != "." && device != ".." {
        Ok(device)
    } else {
        Err(LocalStateError::InvalidDeviceKey {
            key: device.to_string(),
        })
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), LocalStateError> {
    let text = serde_json::to_string_pretty(value)?;
    write_text(path, &text)
}

/// Gravação atômica: temporário no mesmo diretório, `sync`, `rename`.
fn write_text(path: &Path, text: &str) -> Result<(), LocalStateError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("state")
    ));
    {
        let mut handle = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        handle.write_all(text.as_bytes())?;
        handle.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("epbak-localstate-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_device_key_cannot_escape_the_root() {
        assert_eq!(
            device_key("../etc").unwrap_err().to_string(),
            "id de dispositivo `../etc` inválido: use letras, dígitos, `-`, `_` ou `.` (1 a 64)"
        );
        assert!(device_key("").is_err());
        assert!(device_key("tk68-he").is_ok());
        assert!(device_key("HE108").is_ok());
        assert!(device_key("..").is_err());
    }

    #[test]
    fn preferences_round_trip_and_keep_unknown_keys() {
        let dir = scratch("prefs");
        let state = LocalState::new(&dir);
        assert_eq!(state.load_preferences().unwrap(), Preferences::default());
        let mut preferences = Preferences {
            language: Some("pt".to_string()),
            auto_language: false,
            mouse_standby_s: 300,
            ..Preferences::default()
        };
        preferences
            .extra
            .insert("DISABLE_OPEN_OLD_DRIVER_PROMPT_TIME".to_string(), 1.into());
        state.save_preferences(&preferences).unwrap();
        assert_eq!(state.load_preferences().unwrap(), preferences);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_language_marker_is_a_zero_byte_file() {
        let dir = scratch("marker");
        let state = LocalState::new(&dir);
        assert!(!state.language_was_chosen());
        let path = state.mark_language_chosen().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().len(), 0);
        assert!(state.language_was_chosen());
        // Chamar de novo não é erro nem apaga nada.
        assert_eq!(state.mark_language_chosen().unwrap(), path);
        fs::remove_dir_all(&dir).unwrap();
    }
}
