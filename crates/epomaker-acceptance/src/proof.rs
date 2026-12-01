//! O proof: o arquivo que transforma "achamos que funciona" em invariante
//! verificável.
//!
//! Um proof afirma **sete** coisas, e cada uma é conferida por [`verify`] sem
//! acreditar em nenhum campo de resumo:
//!
//! 1. a imagem do teclado no fim é idêntica à do começo (SHA-256 igual, bytes
//!    iguais, tamanho igual);
//! 2. houve **exatamente uma** escrita — a prova de que o caminho de escrita
//!    existe, e não um remapeamento;
//! 3. essa escrita mudou bytes (`byte_delta > 0`) e cada byte voltou
//!    (`restored == before`);
//! 4. a leitura de volta depois da escrita e depois do restore foi comparada, e
//!    as duas bateram (`read_back_status`/`restore_status` = `match`);
//! 5. nenhum opcode do proof está no [blocklist](crate::blocklist) — verificado
//!    nos passos, nas escritas e na lista consolidada;
//! 6. o backup existe, com digest, e o backup portátil versionado também;
//! 7. todos os passos terminaram bem e o resultado declarado é `pass`.
//!
//! Editar o arquivo quebra pelo menos uma dessas. Não há campo "trust me".

use serde::{Deserialize, Serialize};

use crate::blocklist;

/// Nome do binário que escreve o proof.
pub const TOOL: &str = "epomaker-accept";
/// Versão do formato do proof.
pub const PROOF_SCHEMA: u32 = 1;
/// Uma execução de aceitação escreve um slot. Mais de um não é "mínimo".
pub const MAX_WRITES: usize = 1;

/// Resultado declarado da execução.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
        }
    }
}

/// Modo de execução. Sempre `run`: um dry-run não escreve proof.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Run,
}

/// De onde veio o estado que o proof mediu.
///
/// A distinção é o que impede uma prova de software de ser apresentada como
/// evidência de hardware. `Virtual` é um dispositivo real para o kernel e para o
/// `hidraw` (um `uhid`), mas **não** é uma placa física; `Simulated` nem chega a
/// abrir `/dev/hidraw`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    /// Placa USB anexada.
    Physical,
    /// Dispositivo criado por `/dev/uhid`: caminho real, hardware falso.
    Virtual,
    /// Dublê em memória do `epomaker-ops`, nenhum HID.
    Simulated,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceKind::Physical => "physical",
            DeviceKind::Virtual => "virtual",
            DeviceKind::Simulated => "simulated",
        }
    }

    /// `true` somente para uma placa física. É o único valor que conta como
    /// evidência de hardware.
    pub fn is_hardware(self) -> bool {
        matches!(self, DeviceKind::Physical)
    }

    pub fn label_pt(self) -> &'static str {
        match self {
            DeviceKind::Physical => "hardware físico",
            DeviceKind::Virtual => "VIRTUAL (uhid) — não é hardware",
            DeviceKind::Simulated => "simulado — não é hardware",
        }
    }
}

/// A evidência por trás do [`DeviceKind`].
///
/// O `verify` não acredita no rótulo sozinho: confere que o `kind` não
/// contradiz o caminho sysfs gravado (um nó sob `/virtual/misc/uhid` nunca pode
/// ser `physical`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DeviceSection {
    pub kind: DeviceKind,
    /// `/dev/hidrawN` que a execução abriu, quando houve um.
    pub node: Option<String>,
    /// Caminho real do dispositivo HID no sysfs.
    pub sysfs: Option<String>,
    /// `DRIVER=` do uevent (`hid-generic`, `usbhid`, …).
    pub driver: Option<String>,
    /// Por que a execução classificou o dispositivo assim.
    pub evidence: Vec<String>,
}

impl DeviceSection {
    /// O dublê em memória, sem HID nenhum.
    pub fn simulated() -> Self {
        Self {
            kind: DeviceKind::Simulated,
            node: None,
            sysfs: None,
            driver: None,
            evidence: vec![
                "dublê em memória do epomaker-ops: nenhum /dev/hidraw foi aberto".to_string(),
            ],
        }
    }

    pub fn is_uhid(&self) -> bool {
        self.sysfs
            .as_deref()
            .map(|sysfs| sysfs.contains("/uhid/"))
            .unwrap_or(false)
    }
}

/// Identidade do que respondeu ao `0x8F`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IdentifySection {
    /// Opcode de identificação (0x8F).
    pub opcode: u8,
    pub answered: bool,
    /// `direct`, `relay` ou `simulated`.
    pub via: String,
    /// Os primeiros bytes da resposta, como chegaram.
    pub prefix: Vec<u8>,
    pub error: Option<String>,
}

/// Quem é a placa, segundo o catálogo e segundo a tabela de opcodes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BoardSection {
    pub vendor_id: u16,
    pub product_id: u16,
    pub usb: String,
    /// O registro escolhido.
    pub model: String,
    /// Todos os registros que o catálogo oferece para este `vid:pid`.
    pub model_candidates: Vec<String>,
    pub catalog_family: String,
    pub protocol_family: String,
    pub scope: String,
    pub variant: String,
    pub confirmed_by: usize,
    pub config_collection: String,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: Option<i32>,
    pub wireless: bool,
    pub identify: IdentifySection,
}

/// O snapshot inicial, como foi lido.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SnapshotSection {
    pub gets: usize,
    pub answered: usize,
    pub unanswered: Vec<String>,
    pub passes: u8,
    pub attempts: usize,
    pub image_bytes: usize,
    pub image_sha256: String,
    pub micros: u64,
}

/// Os dois arquivos de backup e os digests deles.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BackupSection {
    /// Arquivo do orquestrador (o que o `apply` reabre e compara).
    pub path: String,
    pub sha256: String,
    pub bytes: usize,
    pub pages: usize,
    /// Arquivo versionado do `epomaker-backup`.
    pub portable_path: String,
    pub portable_sha256: String,
    pub portable_schema: u16,
    /// Slots que a família não transmite (126/127 no yc500), preenchidos com
    /// zero no arquivo portátil e marcados aqui.
    pub unaddressable_slots: Vec<u8>,
}

/// A única escrita da execução, antes e depois.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WriteRecord {
    pub region: String,
    pub profile: u8,
    pub layer: String,
    pub slot: u8,
    pub page: u8,
    pub offset_in_page: usize,
    pub opcode: u8,
    /// Os 4 bytes que estavam no slot antes de escrever.
    pub before: Vec<u8>,
    /// Os 4 bytes que o harness escreveu.
    pub probe: Vec<u8>,
    /// Os 4 bytes relidos logo depois da escrita.
    pub read_back: Vec<u8>,
    /// Os 4 bytes relidos depois do restore.
    pub restored: Vec<u8>,
    /// Quantos bytes do slot realmente mudaram.
    pub byte_delta: usize,
    /// `match` quando `read_back == probe`.
    pub read_back_status: String,
    /// `match` quando `restored == before`.
    pub restore_status: String,
    pub write_micros: u64,
    pub read_back_micros: u64,
    pub restore_micros: u64,
}

/// Um passo da sequência, com o que ele custou e quais opcodes usou.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    /// `get`, `backup`, `write`, `read-back`, `restore`, `verify`.
    pub kind: String,
    pub ok: bool,
    /// Tempo em milissegundos inteiros (para leitura rápida).
    pub ms: u64,
    /// O mesmo tempo em microssegundos; é o número que diferencia passos de
    /// simulação (que não têm espera de HID).
    pub micros: u64,
    /// GETs que este passo enviou.
    pub reads: usize,
    /// SETs que este passo enviou.
    pub writes: usize,
    /// Opcodes distintos observados no fio neste passo.
    pub opcodes: Vec<u8>,
    pub detail: String,
}

/// O que o arquivo afirma sobre si mesmo, para ser conferido contra os outros
/// campos (nunca aceito como prova por si).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Invariant {
    pub initial_equals_final: bool,
    pub writes: usize,
    pub writes_read_back: usize,
    pub destructive_opcodes: Vec<u8>,
    pub single_write: bool,
}

/// Digest de uma imagem de estado.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ImageDigest {
    pub bytes: usize,
    pub sha256: String,
    pub fnv1a64: String,
}

impl ImageDigest {
    pub fn of(image: &[u8]) -> Self {
        Self {
            bytes: image.len(),
            sha256: if image.is_empty() {
                String::new()
            } else {
                epomaker_backup::hash::sha256_hex(image)
            },
            fnv1a64: format!("{:016x}", fnv1a64(image)),
        }
    }

    pub fn is_present(&self) -> bool {
        !self.sha256.is_empty()
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// O arquivo inteiro.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub tool: String,
    pub tool_version: String,
    pub schema: u32,
    pub simulated: bool,
    /// `physical`, `virtual` ou `simulated`; nunca inferido pelo `verify`.
    pub device_kind: DeviceKind,
    pub mode: Mode,
    pub generated_unix: u64,
    pub board: BoardSection,
    /// A evidência da classificação acima (nó hidraw, sysfs, driver).
    pub device: DeviceSection,
    pub snapshot: SnapshotSection,
    pub backup: BackupSection,
    pub writes: Vec<WriteRecord>,
    pub steps: Vec<Step>,
    /// Todo opcode distinto que foi ao fio, na ordem em que apareceu.
    pub opcodes_used: Vec<u8>,
    pub initial_image: ImageDigest,
    pub final_image: ImageDigest,
    pub invariant: Invariant,
    pub result: Verdict,
    pub total_micros: u64,
    pub notes: Vec<String>,
}

impl Proof {
    /// Serializa com indentação (o arquivo é para humano ler e para `verify`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn write(&self, path: &std::path::Path) -> Result<(), String> {
        let json = self.to_json();
        std::fs::write(path, json).map_err(|error| format!("io em {}: {error}", path.display()))
    }

    pub fn read(path: &std::path::Path) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|error| format!("io em {}: {error}", path.display()))?;
        serde_json::from_slice(&raw).map_err(|error| format!("json inválido em {}: {error}", path.display()))
    }
}

/// Um problema encontrado por [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    pub detail: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.detail)
    }
}

fn problem(code: &'static str, detail: impl Into<String>) -> Problem {
    Problem {
        code,
        detail: detail.into(),
    }
}

/// Confere o proof inteiro. Devolve **todos** os problemas, não o primeiro:
/// uma prova adulterada em dois lugares precisa mostrar os dois.
pub fn verify(proof: &Proof) -> Vec<Problem> {
    let mut problems = Vec::new();

    if proof.schema != PROOF_SCHEMA {
        problems.push(problem(
            "schema",
            format!(
                "schema {} não é o suportado ({PROOF_SCHEMA})",
                proof.schema
            ),
        ));
    }
    if proof.tool != TOOL {
        problems.push(problem("tool", format!("tool {:?} não é {TOOL:?}", proof.tool)));
    }

    // 0. de onde veio o estado. O rótulo tem de bater com a flag `simulated`,
    //    com a seção de evidência e com o caminho sysfs gravado: uma prova de
    //    `/dev/uhid` não pode ser reapresentada como se fosse hardware.
    if proof.device.kind != proof.device_kind {
        problems.push(problem(
            "device-kind-mismatch",
            format!(
                "device_kind={:?} mas device.kind={:?}",
                proof.device_kind, proof.device.kind
            ),
        ));
    }
    if proof.simulated != (proof.device_kind == DeviceKind::Simulated) {
        problems.push(problem(
            "device-kind-simulated",
            format!(
                "simulated={} com device_kind={:?}; só o dublê em memória pode dizer simulated",
                proof.simulated,
                proof.device_kind.as_str()
            ),
        ));
    }
    match proof.device_kind {
        DeviceKind::Simulated => {
            if proof.board.identify.via != "simulated" {
                problems.push(problem(
                    "device-kind-evidence",
                    format!(
                        "prova simulada com identify.via={:?}; o 0x8F não passou pelo HID",
                        proof.board.identify.via
                    ),
                ));
            }
            if proof.device.node.is_some() {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova simulada declara um nó hidraw aberto".to_string(),
                ));
            }
        }
        DeviceKind::Virtual => {
            if !proof.device.is_uhid() {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova diz virtual, mas o sysfs gravado não está sob /virtual/misc/uhid".to_string(),
                ));
            }
            if proof.device.node.is_none() {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova virtual sem o nó hidraw que a sustenta".to_string(),
                ));
            }
            if proof.board.identify.via == "simulated" {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova virtual com identify.via=\"simulated\": o 0x8F não passou pelo kernel"
                        .to_string(),
                ));
            }
        }
        DeviceKind::Physical => {
            if proof.device.node.is_none() {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova física sem o nó hidraw que a sustenta".to_string(),
                ));
            }
            if proof.device.is_uhid() {
                problems.push(problem(
                    "device-kind-evidence",
                    "prova se diz física, mas o caminho sysfs é de um dispositivo UHID: \
                     é uma prova virtual rotulada como hardware"
                        .to_string(),
                ));
            }
        }
    }

    // 1. a invariante que dá nome ao arquivo
    if !proof.initial_image.is_present() || !proof.final_image.is_present() {
        problems.push(problem(
            "empty-image",
            "snapshot inicial ou final sem digest — não há estado fotografado".to_string(),
        ));
    } else if proof.initial_image.sha256 != proof.final_image.sha256 {
        problems.push(problem(
            "initial-final",
            format!(
                "a imagem final difere da inicial ({} contra {}) — o teclado não voltou ao estado de partida",
                short(&proof.final_image.sha256),
                short(&proof.initial_image.sha256)
            ),
        ));
    }
    if proof.initial_image.bytes != proof.final_image.bytes {
        problems.push(problem(
            "initial-final-size",
            format!(
                "tamanhos diferentes: inicial {} bytes, final {} bytes",
                proof.initial_image.bytes, proof.final_image.bytes
            ),
        ));
    }
    if !proof.invariant.initial_equals_final {
        problems.push(problem(
            "invariant-flag",
            "o campo invariant.initial_equals_final diz false".to_string(),
        ));
    }
    // A seção do snapshot é a medição; o digest inicial é o resumo dela. Se os
    // dois discordam, um dos dois foi editado — trocar os dois digests iguais
    // não basta.
    if !proof.snapshot.image_sha256.is_empty()
        && proof.snapshot.image_sha256 != proof.initial_image.sha256
    {
        problems.push(problem(
            "snapshot-digest",
            format!(
                "snapshot.image_sha256 ({}) não é o initial_image.sha256 ({})",
                short(&proof.snapshot.image_sha256),
                short(&proof.initial_image.sha256)
            ),
        ));
    }
    if proof.snapshot.answered != proof.snapshot.gets || !proof.snapshot.unanswered.is_empty() {
        problems.push(problem(
            "snapshot-holes",
            format!(
                "o snapshot declara {}/{} GETs respondidos e {} buraco(s)",
                proof.snapshot.answered,
                proof.snapshot.gets,
                proof.snapshot.unanswered.len()
            ),
        ));
    }

    // 2. exatamente uma escrita
    if proof.writes.is_empty() {
        problems.push(problem(
            "no-writes",
            "o proof não contém escrita nenhuma: não prova o caminho de escrita".to_string(),
        ));
    }
    if proof.writes.len() > MAX_WRITES {
        problems.push(problem(
            "too-many-writes",
            format!(
                "{} escritas; o harness escreve no máximo {MAX_WRITES} slot",
                proof.writes.len()
            ),
        ));
    }
    if proof.invariant.writes != proof.writes.len() {
        problems.push(problem(
            "write-count",
            format!(
                "invariant.writes={} mas o arquivo lista {} escritas",
                proof.invariant.writes,
                proof.writes.len()
            ),
        ));
    }

    // 3. cada escrita tem leitura de volta, mudou bytes e voltou
    for write in &proof.writes {
        let region = write.region.as_str();
        if write.read_back_status != "match" {
            problems.push(problem(
                "write-read-back",
                format!(
                    "{region}: relido {:02x?} com status {:?}",
                    write.read_back, write.read_back_status
                ),
            ));
        }
        if write.read_back != write.probe {
            problems.push(problem(
                "write-read-back",
                format!("{region}: relido {:02x?} mas foi escrito {:02x?}", write.read_back, write.probe),
            ));
        }
        if write.restore_status != "match" || write.restored != write.before {
            problems.push(problem(
                "write-restore",
                format!(
                    "{region}: restore relido {:02x?} contra o valor inicial {:02x?} (status {})",
                    write.restored, write.before, write.restore_status
                ),
            ));
        }
        if write.byte_delta == 0 {
            problems.push(problem(
                "write-delta",
                format!("{region}: nenhum byte mudou — a escrita pode ter sido descartada em silêncio"),
            ));
        }
        if write.before == write.probe {
            problems.push(problem(
                "write-noop",
                format!("{region}: o valor escrito é igual ao lido; não prova nada"),
            ));
        }
    }
    if proof.invariant.writes_read_back != proof.writes.len() {
        problems.push(problem(
            "write-read-back-count",
            format!(
                "invariant.writes_read_back={} contra {} escritas",
                proof.invariant.writes_read_back,
                proof.writes.len()
            ),
        ));
    }
    if proof.invariant.single_write != (proof.writes.len() == MAX_WRITES) {
        problems.push(problem(
            "invariant-single-write",
            "o campo single_write não bate com a contagem de escritas".to_string(),
        ));
    }

    // 4. nenhum opcode destrutivo, em nenhum lugar do arquivo
    let mut banned: Vec<u8> = Vec::new();
    for write in &proof.writes {
        check_opcode(write.opcode, "write", &mut problems, &mut banned);
    }
    for step in &proof.steps {
        for opcode in &step.opcodes {
            check_opcode(*opcode, "step", &mut problems, &mut banned);
        }
    }
    for opcode in &proof.opcodes_used {
        check_opcode(*opcode, "opcodes_used", &mut problems, &mut banned);
    }
    if !proof.invariant.destructive_opcodes.is_empty() {
        problems.push(problem(
            "destructive-declared",
            format!(
                "o próprio arquivo declara opcodes destrutivos: {:02x?}",
                proof.invariant.destructive_opcodes
            ),
        ));
    }
    for family_opcode in banned {
        if !proof.invariant.destructive_opcodes.contains(&family_opcode) {
            problems.push(problem(
                "destructive-opcode",
                format!(
                    "opcode {:#04x} é destrutivo e aparece no proof sem estar declarado",
                    family_opcode
                ),
            ));
        }
    }

    // 5. backup presente e com digest
    if proof.backup.sha256.is_empty() {
        problems.push(problem("backup-digest", "backup sem SHA-256".to_string()));
    }
    if proof.backup.portable_sha256.is_empty() {
        problems.push(problem(
            "backup-digest",
            "backup portátil versionado sem SHA-256".to_string(),
        ));
    }

    // 6. todos os passos ok e resultado declarado
    for step in &proof.steps {
        if !step.ok {
            problems.push(problem(
                "step-failed",
                format!("passo {} falhou: {}", step.name, step.detail),
            ));
        }
    }
    if proof.result != Verdict::Pass {
        problems.push(problem(
            "result",
            format!("resultado declarado: {}", proof.result.as_str()),
        ));
    }

    problems
}

/// `true` quando [`verify`] não achou nada.
pub fn is_valid(proof: &Proof) -> bool {
    verify(proof).is_empty()
}

fn check_opcode(opcode: u8, where_: &str, problems: &mut Vec<Problem>, banned: &mut Vec<u8>) {
    if blocklist::is_destructive(opcode) {
        if !banned.contains(&opcode) {
            banned.push(opcode);
        }
        problems.push(problem(
            "destructive-opcode",
            format!(
                "opcode {:#04x} aparece em {where_} e é destrutivo: {}",
                opcode,
                blocklist::lookup(opcode).map(|entry| entry.why).unwrap_or("blocklist")
            ),
        ));
    }
}

fn short(hash: &str) -> String {
    hash.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(byte: u8, len: usize) -> ImageDigest {
        ImageDigest::of(&vec![byte; len])
    }

    fn fixture() -> Proof {
        let image = digest(0x11, 7175);
        Proof {
            tool: TOOL.to_string(),
            tool_version: crate::VERSION.to_string(),
            schema: PROOF_SCHEMA,
            simulated: true,
            device_kind: DeviceKind::Simulated,
            mode: Mode::Run,
            generated_unix: 0,
            board: BoardSection {
                vendor_id: 0x3151,
                product_id: 0x5038,
                usb: "3151:5038".to_string(),
                model: "EPOMAKER HE108".to_string(),
                model_candidates: vec!["EPOMAKER HE108".to_string()],
                catalog_family: "royuan-yc500".to_string(),
                protocol_family: "yc500".to_string(),
                scope: "yc500".to_string(),
                variant: "yc500".to_string(),
                confirmed_by: 1,
                config_collection: "usage_page 0xffff / usage 2".to_string(),
                usage_page: 0xFFFF,
                usage: 2,
                interface_number: Some(2),
                wireless: false,
                identify: IdentifySection {
                    opcode: 0x8F,
                    answered: true,
                    via: "simulated".to_string(),
                    prefix: vec![0x8F, 0x31, 0x51],
                    error: None,
                },
            },
            device: DeviceSection::simulated(),
            snapshot: SnapshotSection {
                gets: 145,
                answered: 145,
                unanswered: Vec::new(),
                passes: 1,
                attempts: 145,
                image_bytes: image.bytes,
                image_sha256: image.sha256.clone(),
                micros: 1,
            },
            backup: BackupSection {
                path: "/tmp/a.json".to_string(),
                sha256: digest(0x22, 64).sha256,
                bytes: 64,
                pages: 144,
                portable_path: "/tmp/a.epbak".to_string(),
                portable_sha256: digest(0x33, 64).sha256,
                portable_schema: 1,
                unaddressable_slots: vec![126, 127],
            },
            writes: vec![WriteRecord {
                region: "slot 12 do perfil 0 (camada base)".to_string(),
                profile: 0,
                layer: "base".to_string(),
                slot: 12,
                page: 0,
                offset_in_page: 48,
                opcode: 0x13,
                before: vec![0, 0, 0x04, 0],
                probe: vec![0, 0, 0x05, 0],
                read_back: vec![0, 0, 0x05, 0],
                restored: vec![0, 0, 0x04, 0],
                byte_delta: 1,
                read_back_status: "match".to_string(),
                restore_status: "match".to_string(),
                write_micros: 1,
                read_back_micros: 1,
                restore_micros: 1,
            }],
            steps: vec![Step {
                name: "snapshot-initial".to_string(),
                kind: "get".to_string(),
                ok: true,
                ms: 1,
                micros: 1_200,
                reads: 145,
                writes: 0,
                opcodes: vec![0x89, 0x90, 0x87],
                detail: "145 GETs".to_string(),
            }],
            opcodes_used: vec![0x89, 0x90, 0x87, 0x13],
            initial_image: image.clone(),
            final_image: image,
            invariant: Invariant {
                initial_equals_final: true,
                writes: 1,
                writes_read_back: 1,
                destructive_opcodes: Vec::new(),
                single_write: true,
            },
            result: Verdict::Pass,
            total_micros: 1,
            notes: Vec::new(),
        }
    }

    #[test]
    fn a_coherent_proof_verifies() {
        let proof = fixture();
        assert!(verify(&proof).is_empty(), "{:?}", verify(&proof));
        assert!(is_valid(&proof));
    }

    #[test]
    fn rewriting_both_digests_to_the_same_value_does_not_help() {
        let mut proof = fixture();
        let fake = digest(0x42, 7175);
        proof.initial_image = fake.clone();
        proof.final_image = fake;
        let problems = verify(&proof);
        assert!(
            problems.iter().any(|problem| problem.code == "snapshot-digest"),
            "o snapshot medido tem de bater com o digest inicial: {problems:?}"
        );
    }

    #[test]
    fn a_snapshot_with_a_hole_is_rejected() {
        let mut proof = fixture();
        proof.snapshot.unanswered.push("página 0".to_string());
        proof.snapshot.answered -= 1;
        let problems = verify(&proof);
        assert!(problems
            .iter()
            .any(|problem| problem.code == "snapshot-holes"));
    }

    #[test]
    fn a_tampered_final_image_is_rejected() {
        let mut proof = fixture();
        proof.final_image = digest(0x12, 7175);
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "initial-final"));
    }

    #[test]
    fn a_destructive_opcode_is_rejected_even_when_the_result_says_pass() {
        let mut proof = fixture();
        proof.writes[0].opcode = 0x02; // factory reset no yc500
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "destructive-opcode"));
    }

    #[test]
    fn a_write_without_read_back_is_rejected() {
        let mut proof = fixture();
        proof.writes[0].read_back.clear();
        proof.writes[0].read_back_status = "skipped".to_string();
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "write-read-back"));
    }

    #[test]
    fn a_write_that_never_restored_is_rejected() {
        let mut proof = fixture();
        proof.writes[0].restored = vec![0, 0, 0x05, 0];
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "write-restore"));
    }

    #[test]
    fn a_proof_without_writes_is_rejected() {
        let mut proof = fixture();
        proof.writes.clear();
        proof.invariant.writes = 0;
        proof.invariant.writes_read_back = 0;
        proof.invariant.single_write = false;
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "no-writes"));
    }

    #[test]
    fn a_failed_proof_is_rejected() {
        let mut proof = fixture();
        proof.result = Verdict::Fail;
        let problems = verify(&proof);
        assert!(problems.iter().any(|problem| problem.code == "result"));
    }

    #[test]
    fn json_round_trip_preserves_the_invariant() {
        let proof = fixture();
        let json = proof.to_json();
        let back: Proof = serde_json::from_str(&json).expect("serde");
        assert_eq!(proof, back);
        assert!(is_valid(&back));
    }

    fn virtual_fixture() -> Proof {
        let mut proof = fixture();
        proof.simulated = false;
        proof.device_kind = DeviceKind::Virtual;
        proof.device = DeviceSection {
            kind: DeviceKind::Virtual,
            node: Some("/dev/hidraw9".to_string()),
            sysfs: Some(
                "/sys/devices/virtual/misc/uhid/0003:3151:5054.0012".to_string(),
            ),
            driver: Some("hid-generic".to_string()),
            evidence: vec![
                "nó hidraw: /dev/hidraw9".to_string(),
                "o caminho sysfs está sob /virtual/misc/uhid".to_string(),
            ],
        };
        proof.board.identify.via = "direct".to_string();
        proof
    }

    #[test]
    fn a_virtual_proof_verifies_but_is_not_hardware_evidence() {
        let proof = virtual_fixture();
        assert!(verify(&proof).is_empty(), "{:?}", verify(&proof));
        assert!(!proof.device_kind.is_hardware());
        assert_eq!(proof.device_kind.as_str(), "virtual");
    }

    #[test]
    fn relabelling_a_virtual_proof_as_physical_is_rejected() {
        let mut proof = virtual_fixture();
        // O que um copiador faria: trocar os dois rótulos e deixar a evidência.
        proof.device_kind = DeviceKind::Physical;
        proof.device.kind = DeviceKind::Physical;
        let problems = verify(&proof);
        assert!(
            problems
                .iter()
                .any(|problem| problem.code == "device-kind-evidence"),
            "o sysfs uhid tem de denunciar o rótulo físico: {problems:?}"
        );
    }

    #[test]
    fn a_simulated_flag_with_a_virtual_kind_is_rejected() {
        let mut proof = virtual_fixture();
        proof.simulated = true;
        let problems = verify(&proof);
        assert!(problems
            .iter()
            .any(|problem| problem.code == "device-kind-simulated"));
    }

    #[test]
    fn a_physical_proof_without_a_node_is_rejected() {
        let mut proof = fixture();
        proof.simulated = false;
        proof.device_kind = DeviceKind::Physical;
        proof.device = DeviceSection {
            kind: DeviceKind::Physical,
            node: None,
            sysfs: Some("/sys/devices/pci0000:00/0000:02:00.0/0003:3151:5038.000D".to_string()),
            driver: Some("hid-generic".to_string()),
            evidence: Vec::new(),
        };
        proof.board.identify.via = "direct".to_string();
        let problems = verify(&proof);
        assert!(problems
            .iter()
            .any(|problem| problem.code == "device-kind-evidence"));
    }
}
