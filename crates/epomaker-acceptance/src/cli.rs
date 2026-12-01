//! Linha de comando: `probe`, `run`, `verify`.
//!
//! Códigos de saída (contrato, não sugestão):
//!
//! | código | significado |
//! |---|---|
//! | 0 | deu certo |
//! | 1 | falhou (sem hardware, identify sem resposta, proof inválido) |
//! | 2 | recusado: falta `--yes` |
//! | 3 | identidade ou variante de protocolo não resolvida |
//! | 4 | gate de snapshot (GETs sem resposta) ou slot não endereçável |
//! | 64 | linha de comando inválida |
//!
//! O parser é estrito de propósito: uma flag desconhecida é erro, não um
//! `--yes` que passou batido.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use epomaker_ops::SimulatedKeyboard;

use crate::audit::Audited;
use epomaker_registry::Registry;
use royuan_codec::{Family, LayerKind};

use crate::board::{self, Candidate, ResolvedBoard};
use crate::hidkey::HidKeyboard;
use crate::proof::{self, DeviceKind, Proof};
use crate::probe::{self, ProbeOptions};
use crate::run::{self, plan_text, Outcome, RunConfig};
use crate::slot::{self, SlotConfig};

const USAGE: &str = "\
epomaker-accept — harness de aceitação de hardware EPOMAKER/ROYUAN

USO
  epomaker-accept probe [--vid 0x3151 --pid 0x5038] [--simulate] [--virtual] [--family yc500|gen2] [--json]
      Enumera HID, resolve a placa no catálogo e pergunta o 0x8f (direto ou pelo relay).
      --virtual só considera dispositivos criados por /dev/uhid (o board de teste).

  epomaker-accept run [--yes] [--simulate] [--virtual] [opções]
      Sem --yes: imprime o plano e sai com 2, sem enviar um frame.
      Com --yes: snapshot, backup, UMA escrita reversível, leitura de volta, restore,
      snapshot final e proof em JSON, com device_kind = physical | virtual | simulated.

  epomaker-accept verify ARQUIVO [--json] [--require-hardware]
      Confere a consistência do proof (inicial = final, leitura de volta em toda
      escrita, nenhum opcode destrutivo) e sai com 0 ou 1. Prova virtual é válida e
      marcada como tal; --require-hardware recusa qualquer coisa que não seja placa física.

  epomaker-accept slot [--yes] [--vid HEX --pid HEX] [--slot N] [--profile N] [--proof PATH]
      Sem --yes: imprime o plano e sai com 2, sem enviar um frame.
      Com --yes: 0x8f, leitura do keymap base (8 páginas de 64 bytes por perfil no
      gen2), UMA escrita de slot com commit, 100 ms, leitura de volta, restore pelo
      mesmo frame único, releitura, keymap final e proof — recusa se inicial ≠ final.

OPÇÕES DE slot
  --vid HEX / --pid HEX      placa alvo (sem isso, a primeira do catálogo anexada)
  --slot N                   slot de teste, camada base (padrão 12)
  --profile N                perfil do slot (0..7, padrão 0)
  --proof CAMINHO            proof JSON (padrão epomaker-accept.slot.proof.json); o
                             backup cru e o portátil saem ao lado, com outra extensão

OPÇÕES DE run
  --vid HEX / --pid HEX      placa alvo (sem isso, a primeira placa do catálogo anexada)
  --virtual                  exige um nó UHID e o marca como virtual no proof
  --family FAMÍLIA           yc500 (padrão no simulado) ou gen2
  --backup CAMINHO           backup do orquestrador (padrão epomaker-accept.backup.json)
  --portable CAMINHO         backup versionado do epomaker-backup (padrão <backup>.epbak)
  --proof CAMINHO            proof JSON (padrão epomaker-accept.proof.json)
  --profile N                perfil do slot de teste (0..7, padrão 0)
  --slot N                   slot de teste (padrão 12)
  --layer base|fn            camada do slot (padrão base)
  --max-unanswered N         GETs sem resposta tolerados (padrão 0)
  --retries N                releituras por GET (padrão 1)

O blocklist (reset 0x01/0x02, userpic 0x0c, macro 0x0b/0x16) não tem flag de
escape: a sequência nunca envia um desses opcodes, e verify recusa prova que os
contenha.
";

/// Argumentos já separados em flags com valor e interruptores.
#[derive(Debug, Default)]
struct Parsed {
    values: BTreeMap<String, String>,
    switches: Vec<String>,
}

impl Parsed {
    fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|switch| switch == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn number_u8(&self, name: &str) -> Result<Option<u8>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<u8>()
                .map(Some)
                .map_err(|_| format!("--{name} espera um número 0..255, veio {raw:?}")),
        }
    }

    fn number_u16(&self, name: &str) -> Result<Option<u16>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(raw) => parse_u16(raw)
                .map(Some)
                .ok_or_else(|| format!("--{name} espera um id USB (0x3151 ou 12625), veio {raw:?}")),
        }
    }

    fn number_usize(&self, name: &str) -> Result<Option<usize>, String> {
        match self.value(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<usize>()
                .map(Some)
                .map_err(|_| format!("--{name} espera um inteiro, veio {raw:?}")),
        }
    }
}

fn parse_u16(raw: &str) -> Option<u16> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u16::from_str_radix(hex, 16).ok()
    } else {
        trimmed.parse::<u16>().ok()
    }
}

fn parse_args(args: &[String], value_flags: &[&str], switch_flags: &[&str]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].clone();
        if !arg.starts_with("--") {
            return Err(format!("argumento inesperado: {arg:?}"));
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (arg.clone(), None),
        };
        if value_flags.contains(&name.as_str()) {
            let value = match inline {
                Some(value) => value,
                None => {
                    index += 1;
                    args.get(index)
                        .cloned()
                        .ok_or_else(|| format!("{name} exige um valor"))?
                }
            };
            parsed
                .values
                .insert(name.trim_start_matches("--").to_string(), value);
        } else if switch_flags.contains(&name.as_str()) {
            if inline.is_some() {
                return Err(format!("{name} não aceita valor"));
            }
            parsed
                .switches
                .push(name.trim_start_matches("--").to_string());
        } else {
            return Err(format!("flag desconhecida: {name}"));
        }
        index += 1;
    }
    Ok(parsed)
}

fn family_of(raw: &str) -> Result<Family, String> {
    match raw {
        "yc500" | "royuan-yc500" | "y1" => Ok(Family::Yc500),
        "gen2" | "royuan-gen2" | "yc500-v2" => Ok(Family::Gen2),
        other => Err(format!("família desconhecida: {other:?} (use yc500 ou gen2)")),
    }
}

fn layer_of(raw: &str) -> Result<LayerKind, String> {
    match raw {
        "base" => Ok(LayerKind::Base),
        "fn" | "Fn" => Ok(LayerKind::Fn),
        other => Err(format!("camada desconhecida: {other:?} (use base ou fn)")),
    }
}

/// Ponto de entrada. Devolve o código de saída do processo.
pub fn main() -> i32 {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() {
        print!("{USAGE}");
        return crate::EXIT_USAGE;
    }
    if argv[0] == "--help" || argv[0] == "-h" || argv[0] == "help" {
        print!("{USAGE}");
        return crate::EXIT_OK;
    }
    if argv[0] == "--version" {
        println!("epomaker-accept {}", crate::VERSION);
        return crate::EXIT_OK;
    }
    let rest = &argv[1..];
    let outcome = match argv[0].as_str() {
        "probe" => cmd_probe(rest),
        "run" => cmd_run(rest),
        "slot" => cmd_slot(rest),
        "verify" => cmd_verify(rest),
        other => Err(format!("subcomando desconhecido: {other:?}")),
    };
    match outcome {
        Ok(code) => code,
        Err(message) => {
            eprintln!("erro: {message}");
            eprintln!("use `epomaker-accept --help` para a lista de comandos");
            crate::EXIT_USAGE
        }
    }
}

fn cmd_probe(args: &[String]) -> Result<i32, String> {
    let parsed = parse_args(
        args,
        &["--vid", "--pid", "--family"],
        &["--simulate", "--virtual", "--json"],
    )?;
    let prefer = parsed.value("family").map(family_of).transpose()?;
    let simulate = parsed.has("simulate");
    let virtual_only = parsed.has("virtual");
    if simulate && virtual_only {
        return Err("--simulate e --virtual são modos diferentes; escolha um".to_string());
    }
    let options = ProbeOptions {
        vendor_id: parsed.number_u16("vid")?,
        product_id: parsed.number_u16("pid")?,
        simulate,
        virtual_only,
        prefer,
        json: parsed.has("json"),
    };
    let report = probe::probe(&options)?;
    if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report.json()).unwrap_or_else(|_| "{}".to_string())
        );
    } else {
        println!("{}", report.text());
    }
    Ok(report.exit)
}

fn cmd_run(args: &[String]) -> Result<i32, String> {
    let parsed = parse_args(
        args,
        &[
            "--vid",
            "--pid",
            "--family",
            "--backup",
            "--portable",
            "--proof",
            "--profile",
            "--slot",
            "--layer",
            "--max-unanswered",
            "--retries",
        ],
        &["--yes", "--simulate", "--virtual"],
    )?;

    let simulated = parsed.has("simulate");
    let virtual_only = parsed.has("virtual");
    if simulated && virtual_only {
        return Err("--simulate e --virtual são modos diferentes; escolha um".to_string());
    }
    let confirm = parsed.has("yes");
    let mut cfg = RunConfig::new(confirm, simulated);
    if let Some(path) = parsed.value("backup") {
        cfg.backup_path = PathBuf::from(path);
        if parsed.value("portable").is_none() {
            cfg.portable_path = run::with_extension(&cfg.backup_path, "epbak");
        }
    }
    if let Some(path) = parsed.value("portable") {
        cfg.portable_path = PathBuf::from(path);
    }
    if let Some(path) = parsed.value("proof") {
        cfg.proof_path = PathBuf::from(path);
    }
    if let Some(value) = parsed.number_u8("profile")? {
        cfg.profile = value;
    }
    if let Some(value) = parsed.number_u8("slot")? {
        cfg.slot = value;
    }
    if let Some(value) = parsed.number_u8("retries")? {
        cfg.retries = value;
    }
    if let Some(value) = parsed.number_usize("max-unanswered")? {
        cfg.max_unanswered = value;
    }
    if let Some(raw) = parsed.value("layer") {
        cfg.layer = layer_of(raw)?;
    }

    let target = match resolve_target(&parsed, simulated)? {
        Target::Found(resolution) => resolution,
        Target::NoneAttached => {
            println!("{}", if virtual_only {
                "nenhum dispositivo UHID do catálogo está anexado; inicie uhid-kbd (ou passe --vid/--pid de um nó uhid)"
            } else {
                "nenhuma placa do catálogo está anexada; use --simulate ou passe --vid/--pid de uma placa anexada"
            });
            return Ok(crate::EXIT_FAILED);
        }
        Target::Unresolved(detail) => {
            println!("recusado: {detail}");
            return Ok(crate::EXIT_UNRESOLVED);
        }
    };
    let resolution = target;

    if !confirm {
        println!("{}", plan_text(&resolution.board, &cfg));
        return Ok(crate::EXIT_REFUSED);
    }

    let outcome = if simulated {
        let mut keyboard = Audited::new(SimulatedKeyboard::new(resolution.board.family));
        run::execute(&mut keyboard, &resolution.board, &resolution.candidates, &cfg)?
    } else {
        let device = match HidKeyboard::open_auto(&resolution.board) {
            Ok(device) => device,
            Err(error) => {
                println!(
                    "não foi possível abrir {}: {error}",
                    resolution.board.usb()
                );
                return Ok(crate::EXIT_FAILED);
            }
        };
        let facts = match crate::device::inspect(
            resolution.board.vendor_id,
            resolution.board.product_id,
            resolution.board.usage_page,
            resolution.board.usage,
        ) {
            Ok(facts) => facts,
            Err(detail) => {
                println!(
                    "não foi possível classificar o dispositivo {}: {detail}; sem isso não há como \
                     dizer se a prova é hardware ou UHID, então nada será escrito",
                    resolution.board.usb()
                );
                return Ok(crate::EXIT_FAILED);
            }
        };
        if virtual_only && facts.kind != DeviceKind::Virtual {
            println!(
                "recusado: {} não é um nó UHID (device_kind={}), e --virtual exige um; nada foi escrito",
                resolution.board.usb(),
                facts.kind.as_str()
            );
            return Ok(crate::EXIT_FAILED);
        }
        cfg.device = facts.clone();
        println!(
            "aberto {} via {} — {} ({})",
            resolution.board.usb(),
            if device.relayed() { "relay 2.4GHz" } else { "HID direto" },
            facts.kind.label_pt(),
            facts.node.as_deref().unwrap_or("nó desconhecido")
        );
        let mut keyboard = Audited::new(device);
        run::execute(&mut keyboard, &resolution.board, &resolution.candidates, &cfg)?
    };

    report_outcome(&outcome, &cfg.proof_path)
}

/// `slot`: o caminho de escrita que a HE65 V2 aceitou, com proof no mesmo schema.
fn cmd_slot(args: &[String]) -> Result<i32, String> {
    let parsed = parse_args(
        args,
        &["--vid", "--pid", "--slot", "--profile", "--proof"],
        &["--yes"],
    )?;
    let mut cfg = SlotConfig::new(parsed.has("yes"));
    if let Some(value) = parsed.number_u8("profile")? {
        cfg.profile = value;
    }
    if let Some(value) = parsed.number_u8("slot")? {
        cfg.slot = value;
    }
    if let Some(path) = parsed.value("proof") {
        cfg.proof_path = PathBuf::from(path);
        cfg.backup_path = run::with_extension(&cfg.proof_path, "keymap.bin");
        cfg.portable_path = run::with_extension(&cfg.proof_path, "epbak");
    }

    // Alvo pelo catálogo: sem `--yes` nenhum HID é aberto nem enumera o device.
    let registry = Registry::embedded();
    let vendor_id = parsed.number_u16("vid")?;
    let product_id = parsed.number_u16("pid")?;
    if vendor_id.is_some() != product_id.is_some() {
        return Err("--vid e --pid vão juntos".to_string());
    }
    let resolution = match slot::target(&registry, vendor_id, product_id) {
        Ok(Some(resolution)) => resolution,
        Ok(None) => {
            println!(
                "nenhuma placa do catálogo está anexada; passe --vid/--pid de uma placa anexada"
            );
            return Ok(crate::EXIT_FAILED);
        }
        Err(error) => {
            println!("recusado: {error}");
            return Ok(crate::EXIT_UNRESOLVED);
        }
    };
    let board = &resolution.board;

    if slot::ReadGeometry::of(board.family)
        .locate(cfg.slot)
        .is_none()
    {
        let geometry = slot::ReadGeometry::of(board.family);
        println!(
            "recusado: o slot {} não é endereçável na família {} ({} páginas de {} bytes)",
            cfg.slot,
            board.family.name(),
            geometry.pages,
            geometry.width
        );
        return Ok(crate::EXIT_GATE);
    }

    if !cfg.confirm {
        println!("{}", slot::plan_text(board, &cfg));
        return Ok(crate::EXIT_REFUSED);
    }

    let facts = match crate::device::inspect(
        board.vendor_id,
        board.product_id,
        board.usage_page,
        board.usage,
    ) {
        Ok(facts) => facts,
        Err(detail) => {
            println!(
                "não foi possível classificar o dispositivo {}: {detail}; sem isso não há como \
                 dizer se a prova é hardware ou UHID, então nada será escrito",
                board.usb()
            );
            return Ok(crate::EXIT_FAILED);
        }
    };

    let transport = match epomaker_hid::Transport::open_collection(
        board.vendor_id,
        board.product_id,
        board.usage_page,
        board.usage,
    ) {
        Ok(transport) => transport,
        Err(error) => {
            println!("não foi possível abrir {}: {error}", board.usb());
            return Ok(crate::EXIT_FAILED);
        }
    };
    println!(
        "aberto {} — {} ({})",
        board.usb(),
        facts.kind.label_pt(),
        facts.node.as_deref().unwrap_or("nó desconhecido")
    );

    let mut wire = slot::HidWire::new(transport, board.family);
    let outcome = match slot::execute(&mut wire, board, &resolution.candidates, &facts, &cfg) {
        Ok(outcome) => outcome,
        Err(detail) => {
            println!("{detail}");
            return Ok(crate::EXIT_FAILED);
        }
    };
    report_outcome(&outcome, &cfg.proof_path)
}

/// O alvo de um `run`, antes de abrir qualquer coisa.
enum Target {
    Found(board::Resolution),
    /// Nenhuma placa do catálogo está anexada.
    NoneAttached,
    /// A placa foi pedida ou encontrada, mas não resolve.
    Unresolved(String),
}

fn resolve_target(parsed: &Parsed, simulated: bool) -> Result<Target, String> {
    let prefer = parsed.value("family").map(family_of).transpose()?;
    if simulated {
        return match board::simulate(prefer) {
            Ok(resolution) => Ok(Target::Found(resolution)),
            Err(error) => Ok(Target::Unresolved(error.to_string())),
        };
    }
    let registry = Registry::embedded();
    let ids = match (parsed.number_u16("vid")?, parsed.number_u16("pid")?) {
        (Some(vendor_id), Some(product_id)) => Some((vendor_id, product_id, None)),
        (None, None) => attached_target(&registry, parsed.has("virtual")),
        _ => return Err("--vid e --pid vão juntos".to_string()),
    };
    let Some((vendor_id, product_id, interface)) = ids else {
        return Ok(Target::NoneAttached);
    };
    match board::resolve(&registry, vendor_id, product_id, interface) {
        Ok(resolution) => Ok(Target::Found(resolution)),
        Err(error) => Ok(Target::Unresolved(error.to_string())),
    }
}

fn attached_target(registry: &Registry, virtual_only: bool) -> Option<(u16, u16, Option<i32>)> {
    let interfaces = epomaker_hid::discovery::enumerate().ok()?;
    let virtual_ids = crate::device::virtual_usb_ids();
    interfaces
        .iter()
        .find(|interface| {
            !registry
                .by_usb_ids(interface.vendor_id, interface.product_id)
                .is_empty()
                && (!virtual_only
                    || virtual_ids.contains(&(interface.vendor_id, interface.product_id)))
        })
        .map(|interface| {
            (
                interface.vendor_id,
                interface.product_id,
                Some(interface.interface_number),
            )
        })
}

fn report_outcome(outcome: &Outcome, proof_path: &Path) -> Result<i32, String> {
    match outcome {
        Outcome::DryRun => {
            println!("dry-run: nada foi lido nem escrito");
            Ok(crate::EXIT_REFUSED)
        }
        Outcome::Refused(refusal) => {
            println!("{refusal}");
            Ok(refusal.code.exit_code())
        }
        Outcome::Failed(proof) | Outcome::Passed(proof) => {
            proof
                .write(proof_path)
                .map_err(|error| format!("não foi possível gravar o proof: {error}"))?;
            let written = Proof::read(proof_path)
                .map_err(|error| format!("proof gravado não relê: {error}"))?;
            let problems = proof::verify(&written);

            println!("{}", describe(&written));
            for step in &written.steps {
                println!(
                    "  {} {} ({:.3} ms, {} leitura(s), {} escrita(s)): {}",
                    if step.ok { "✓" } else { "✗" },
                    step.name,
                    step.micros as f64 / 1000.0,
                    step.reads,
                    step.writes,
                    step.detail
                );
            }
            println!("proof: {}", proof_path.display());
            if problems.is_empty() {
                println!("{}", ok_line(&written));
                Ok(crate::EXIT_OK)
            } else {
                for problem in &problems {
                    println!("  ✗ {problem}");
                }
                Ok(crate::EXIT_FAILED)
            }
        }
    }
}

fn ok_line(proof: &Proof) -> String {
    match proof.device_kind {
        DeviceKind::Physical => format!(
            "verify: ok — inicial = final, escrita com leitura de volta, nenhum opcode destrutivo; \
             evidência de hardware físico ({})",
            proof.device.node.as_deref().unwrap_or("hidraw")
        ),
        DeviceKind::Virtual => "verify: ok — inicial = final, escrita com leitura de volta, nenhum \
             opcode destrutivo; prova VIRTUAL (uhid) válida como software, NÃO é evidência de \
             hardware (use --require-hardware para recusar)"
            .to_string(),
        DeviceKind::Simulated => "verify: ok — inicial = final, escrita com leitura de volta, \
             nenhum opcode destrutivo; prova simulada em memória, não é hardware"
            .to_string(),
    }
}

fn describe(proof: &Proof) -> String {
    let write = proof.writes.first();
    format!(
        "{} {} — {} ({}, família {}){}",
        if proof.result == proof::Verdict::Pass {
            "PASS"
        } else {
            "FAIL"
        },
        proof.device_kind.label_pt(),
        proof.board.model,
        proof.board.usb,
        proof.board.protocol_family,
        write
            .map(|write| format!(
                "; {} → {:02x?} → {:02x?} ({} byte(s) diferentes)",
                write.region, write.before, write.probe, write.byte_delta
            ))
            .unwrap_or_default()
    )
}

fn cmd_verify(args: &[String]) -> Result<i32, String> {
    let mut json = false;
    let mut require_hardware = false;
    let mut path: Option<PathBuf> = None;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--require-hardware" => require_hardware = true,
            other if other.starts_with("--") => {
                return Err(format!("flag desconhecida: {other}"));
            }
            other => {
                if path.is_some() {
                    return Err("verify aceita um arquivo só".to_string());
                }
                path = Some(PathBuf::from(other));
            }
        }
    }
    let Some(path) = path else {
        return Err("verify exige o caminho de um proof".to_string());
    };
    let proof = Proof::read(&path).map_err(|error| error.to_string())?;
    let mut problems = proof::verify(&proof);
    if require_hardware && !proof.device_kind.is_hardware() {
        problems.push(proof::Problem {
            code: "not-hardware",
            detail: format!(
                "prova é {} ({}); --require-hardware só aceita device_kind=physical",
                proof.device_kind.as_str(),
                proof
                    .device
                    .node
                    .as_deref()
                    .unwrap_or("nenhum nó hidraw")
            ),
        });
    }
    if json {
        let value = serde_json::json!({
            "path": path.display().to_string(),
            "ok": problems.is_empty(),
            "result": proof.result.as_str(),
            "simulated": proof.simulated,
            "device_kind": proof.device_kind.as_str(),
            "hardware_evidence": proof.device_kind.is_hardware(),
            "device_node": proof.device.node,
            "device_sysfs": proof.device.sysfs,
            "usb": proof.board.usb,
            "writes": proof.writes.len(),
            "initial_sha256": proof.initial_image.sha256,
            "final_sha256": proof.final_image.sha256,
            "problems": problems.iter().map(|problem| serde_json::json!({
                "code": problem.code,
                "detail": problem.detail,
            })).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(if problems.is_empty() {
            crate::EXIT_OK
        } else {
            crate::EXIT_FAILED
        });
    }

    println!("proof: {}", path.display());
    println!("{}", describe(&proof));
    println!(
        "device_kind: {} ({})",
        proof.device_kind.as_str(),
        proof.device_kind.label_pt()
    );
    println!(
        "device: {}",
        proof.device.node.as_deref().unwrap_or("-")
    );
    if let Some(sysfs) = &proof.device.sysfs {
        println!("sysfs: {sysfs}");
    }
    for evidence in &proof.device.evidence {
        println!("  · {evidence}");
    }
    println!(
        "inicial: {} bytes, sha256 {}",
        proof.initial_image.bytes,
        proof.initial_image.sha256
    );
    println!(
        "final:   {} bytes, sha256 {}",
        proof.final_image.bytes,
        proof.final_image.sha256
    );
    println!("opcodes usados: {:02x?}", proof.opcodes_used);
    if problems.is_empty() {
        println!("verify: ok — invariante intacta");
        if proof.device_kind == DeviceKind::Virtual {
            println!(
                "aviso: prova VIRTUAL (uhid) — válida como prova de software; não é evidência de hardware"
            );
        }
        Ok(crate::EXIT_OK)
    } else {
        println!("verify: FALHOU com {} problema(s)", problems.len());
        for problem in &problems {
            println!("  ✗ {problem}");
        }
        Ok(crate::EXIT_FAILED)
    }
}

/// Candidatos do catálogo para a placa resolvida (reuso pelo probe e pelos testes).
pub fn candidates_for(board: &ResolvedBoard) -> Vec<Candidate> {
    board::candidates(&Registry::embedded(), board.vendor_id, board.product_id)
}
