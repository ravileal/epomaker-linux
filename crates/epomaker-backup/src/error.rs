//! Falhas do formato, com a causa nomeada em vez de "backup inválido".
//!
//! O caminho de leitura distingue **truncamento** (o arquivo termina antes do
//! rodapé), **checksum** (o conteúdo cambiou depois de gravado) e **schema**
//! (o arquivo é legítimo, mas de uma geração que esta versão não entende). Um
//! erro de cada classe tem a sua variante porque a reação é diferente:
//! truncado = reenvie/copie de novo; checksum = o arquivo está corrompido;
//! schema = atualize a ferramenta.

use crate::model::DeviceIdentity;

/// Resultado deste crate.
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// O arquivo não começa com a linha `EPOMAKER-BACKUP <n>`.
    #[error("não é um backup EPOMAKER: cabeçalho `EPOMAKER-BACKUP <n>` ausente")]
    NotBackup,

    /// O arquivo termina antes de uma parte obrigatória.
    #[error("backup truncado em {stage}: {detail}")]
    Truncated {
        /// Parte que faltou (`cabeçalho`, `corpo`, `rodapé`).
        stage: &'static str,
        /// O que se esperava encontrar ali.
        detail: String,
    },

    /// Schema mais novo do que esta versão implementa.
    #[error(
        "schema {found} não é suportado (esta versão lê até o {current}); atualize a ferramenta"
    )]
    UnsupportedSchema {
        /// Versão declarada no arquivo.
        found: u16,
        /// Maior versão que este crate lê.
        current: u16,
    },

    /// Migração para uma versão anterior não existe: o formato só avança.
    #[error("migração para trás não existe: schema {from} -> {to}")]
    DowngradeUnsupported {
        /// Versão de origem.
        from: u16,
        /// Versão pedida.
        to: u16,
    },

    /// O SHA-256 do corpo não confere com o rodapé.
    #[error("SHA-256 do arquivo não confere: rodapé diz {expected}, o corpo dá {found}")]
    FileHashMismatch {
        /// Hash gravado no rodapé.
        expected: String,
        /// Hash recalculado sobre o corpo.
        found: String,
    },

    /// Uma seção do corpo não confere com o hash que ela mesma declara.
    #[error("SHA-256 da seção `{section}` não confere: o conteúdo mudou depois da gravação")]
    SectionHashMismatch {
        /// Nome da seção (`identity`, `keymap`, `macros`, `lighting`).
        section: &'static str,
    },

    /// Estrutura reconhecível, conteúdo incoerente.
    #[error("backup corrompido ({what}): {detail}")]
    Corrupt {
        /// Campo ou região onde a incoerência foi detectada.
        what: &'static str,
        /// Descrição do que não fecha.
        detail: String,
    },

    /// Uma camada não tem exatamente 128 slots.
    #[error("perfil {profile} camada {layer}: {found} slots, esperados {expected}")]
    SlotCount {
        /// Índice do perfil.
        profile: u8,
        /// `base` ou `fn`.
        layer: &'static str,
        /// Slots encontrados.
        found: usize,
        /// Slots exigidos.
        expected: usize,
    },

    /// Dois perfis com o mesmo índice.
    #[error("perfil {0} aparece mais de uma vez")]
    DuplicateProfile(u8),

    /// Duas camadas do mesmo tipo no mesmo perfil.
    #[error("perfil {profile}: camada {layer} aparece mais de uma vez")]
    DuplicateLayer {
        /// Índice do perfil.
        profile: u8,
        /// `base` ou `fn`.
        layer: &'static str,
    },

    /// Dois slots de macro com o mesmo índice.
    #[error("slot de macro {0} aparece mais de uma vez")]
    DuplicateMacro(u8),

    /// Duas entradas de iluminação para o mesmo par (perfil, efeito).
    #[error("iluminação do perfil {profile}, efeito {effect} aparece mais de uma vez")]
    DuplicateLighting {
        /// Índice do perfil.
        profile: u8,
        /// Identificador do efeito.
        effect: u8,
    },

    /// Índice de perfil acima do que o protocolo endereça (0..=7).
    #[error("perfil {0} fora da faixa 0..=7")]
    ProfileOutOfRange(u8),

    /// Backup sem nenhum perfil.
    #[error("backup sem perfis: nada para restaurar")]
    NoProfiles,

    /// Blob de macro maior que um slot.
    #[error("macro {index} tem {len} bytes, o slot comporta {max}")]
    MacroTooLong {
        /// Índice do slot.
        index: u8,
        /// Tamanho recebido.
        len: usize,
        /// Tamanho máximo.
        max: usize,
    },

    /// String hexadecimal inválida onde se esperava bytes.
    #[error("{field}: `{value}` não é hexadecimal de {expected} dígitos")]
    InvalidHex {
        /// Campo que carregava o valor.
        field: &'static str,
        /// Valor recebido.
        value: String,
        /// Dígitos esperados (0 = qualquer tamanho).
        expected: usize,
    },

    /// O backup deseja outro modelo: restaurar às cegas gravaria o keymap de
    /// uma placa na outra.
    #[error("backup é de outro modelo: atual é {current}, o arquivo é {desired}; use a política de override para forçar")]
    IdentityMismatch {
        /// Identidade do teclado conectado (ou do backup de referência).
        current: DeviceIdentity,
        /// Identidade do backup que se quer restaurar.
        desired: DeviceIdentity,
    },

    /// Operação de restauração endereça um slot inexistente.
    #[error("operação endereça perfil {profile} camada {layer} slot {index}, fora de 0..127")]
    SlotOutOfRange {
        /// Índice do perfil.
        profile: u8,
        /// `base` ou `fn`.
        layer: &'static str,
        /// Índice do slot.
        index: u8,
    },

    /// JSON inválido no corpo.
    #[error("JSON inválido no corpo do backup: {0}")]
    Json(#[from] serde_json::Error),

    /// A exportação é create-only e o caminho já tem um arquivo.
    #[error("`{path}` já existe: a exportação não sobrescreve backup")]
    AlreadyExists {
        /// Caminho recusado.
        path: String,
    },

    /// Um arquivo recortado foi oferecido como fonte de restauração.
    #[error(
        "`{scope}` é exportação parcial, não backup completo: importe-a ou exporte `full` para restaurar"
    )]
    PartialExport {
        /// Recorte que o arquivo carrega (`macros`, `profile 3`).
        scope: String,
    },

    /// O perfil pedido não está no backup de origem.
    #[error("perfil {0} não existe no backup de origem")]
    ProfileMissing(u8),

    /// Macro com `press` sem `release` (ou `release` sem `press`): gravar
    /// deixaria a tecla presa no host.
    #[error("{0}")]
    MacroBalance(#[from] crate::macro_balance::MacroBalanceError),

    /// Importação de imagem de tela recusada (formato, nome, camada, painel).
    #[error("{0}")]
    ScreenImage(#[from] crate::screen_import::ScreenDecodeError),

    /// Buffer de imagem em disco (`screen_image_buffer`, `db_img_share`).
    #[error("{0}")]
    ImageStore(#[from] crate::image_store::StoreError),

    /// Estado local da máquina (preferências, RT, recuo, idioma, autostart).
    #[error("{0}")]
    LocalState(#[from] crate::localstate::LocalStateError),

    /// Falha de I/O ao ler o arquivo.
    #[error("erro de I/O: {0}")]
    Io(#[from] std::io::Error),
}
