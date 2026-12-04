//! Configuração do ritmo de música: a superfície `Configure` do serviço do
//! fornecedor (`rhythm_analysis.RhythmAnalysisService`).
//!
//! O contrato foi lido do descritor do `rhythm_service.exe` e do cliente JS,
//! não inventado aqui:
//!
//! * campos e números do `Configuration` — `re/analysis/feature-audit/
//!   vendor-services.md:107-115`, espelhando `rhythm_service.exe@0x352610` e
//!   `4790de3e.js@17958`;
//! * faixas e padrões dos controles — `vendor-services.md:117-122`, espelhando
//!   `4790de3e.js@44277` (tabela `j`) e `4790de3e.js@46930` (primeiro
//!   `setConfiguration`).
//!
//! Oito campos atravessam o `Configure`: `audio_device_id` mais sete ajustes
//! de análise. `num_bands` e `fft_size` também existem na mensagem, mas o
//! fornecedor os envia uma única vez com 32 e 512 e não os expõe em controle
//! nenhum; `backgroundScale` (0..100) é só do canvas da UI e nunca cruza o
//! RPC. Por isso os dois primeiros ficam fixos aqui e o último não aparece.
//!
//! Isto é estado de configuração do daemon: não abre HID, não escreve na
//! placa e por isso não pede `confirm`. Quem consome os valores é o cliente
//! (CLI/GUI); o daemon não captura áudio.

use serde_json::{json, Value};

use crate::rpc::RpcError;

/// Método JSON-RPC que aplica a configuração (equivalente ao `Configure`).
pub const METHOD_CONFIGURE: &str = "music.configure";
/// Método JSON-RPC que devolve a configuração efetiva (equivalente ao
/// `GetConfiguration`).
pub const METHOD_READ: &str = "music.read";

/// `num_bands` que o fornecedor envia na primeira configuração.
pub const VENDOR_NUM_BANDS: u32 = 32;
/// `fft_size` que o fornecedor envia na primeira configuração.
pub const VENDOR_FFT_SIZE: u32 = 512;

/// Tipo numérico que o campo aceita.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    Integer,
}

/// Uma linha da tabela de parâmetros: nome no protocolo, faixa e padrão.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Nome exato do campo no `Configuration`.
    pub field: &'static str,
    /// Menor valor que o controle do fornecedor permite.
    pub min: f64,
    /// Maior valor que o controle do fornecedor permite.
    pub max: f64,
    /// Valor que o fornecedor envia quando ainda não há configuração salva.
    pub default: f64,
    /// Passo do controle na UI (informativo; o protocolo é float).
    pub step: f64,
    /// `Integer` só para `attack_frames`, que é `int32` no descritor.
    pub kind: Kind,
}

/// Os sete ajustes de análise, na ordem do descritor (campos 4 a 10).
pub const SPECS: [Spec; 7] = [
    Spec {
        field: "gain",
        min: 1.0,
        max: 20.0,
        default: 10.0,
        step: 1.0,
        kind: Kind::Float,
    },
    Spec {
        field: "tilt_factor",
        min: 0.0,
        max: 2.0,
        default: 0.5,
        step: 0.01,
        kind: Kind::Float,
    },
    Spec {
        field: "contrast_factor",
        min: 0.5,
        max: 4.0,
        default: 2.0,
        step: 0.01,
        kind: Kind::Float,
    },
    Spec {
        field: "release_factor",
        min: 0.5,
        max: 0.99,
        default: 0.85,
        step: 0.01,
        kind: Kind::Float,
    },
    Spec {
        field: "min_db",
        min: -80.0,
        max: -20.0,
        default: -60.0,
        step: 0.1,
        kind: Kind::Float,
    },
    Spec {
        field: "max_db",
        min: -20.0,
        max: 20.0,
        default: 0.0,
        step: 0.1,
        kind: Kind::Float,
    },
    Spec {
        field: "attack_frames",
        min: 1.0,
        max: 20.0,
        default: 5.0,
        step: 1.0,
        kind: Kind::Integer,
    },
];

/// Nomes aceitos por `music.configure`, na ordem em que o relatório os lista.
pub const FIELDS: [&str; 8] = [
    "audio_device_id",
    "gain",
    "tilt_factor",
    "contrast_factor",
    "release_factor",
    "min_db",
    "max_db",
    "attack_frames",
];

/// Configuração efetiva do ritmo.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicConfig {
    /// Id/nome do dispositivo de áudio; vazio = padrão do sistema, como o
    /// fornecedor envia (`audioDeviceId: ""` em `4790de3e.js@46930`).
    pub audio_device_id: String,
    pub gain: f32,
    pub tilt_factor: f32,
    pub contrast_factor: f32,
    pub release_factor: f32,
    pub min_db: f32,
    pub max_db: f32,
    pub attack_frames: u32,
}

impl Default for MusicConfig {
    fn default() -> Self {
        let mut config = Self {
            audio_device_id: String::new(),
            gain: 0.0,
            tilt_factor: 0.0,
            contrast_factor: 0.0,
            release_factor: 0.0,
            min_db: 0.0,
            max_db: 0.0,
            attack_frames: 0,
        };
        for spec in SPECS {
            match spec.field {
                "gain" => config.gain = spec.default as f32,
                "tilt_factor" => config.tilt_factor = spec.default as f32,
                "contrast_factor" => config.contrast_factor = spec.default as f32,
                "release_factor" => config.release_factor = spec.default as f32,
                "min_db" => config.min_db = spec.default as f32,
                "max_db" => config.max_db = spec.default as f32,
                "attack_frames" => config.attack_frames = spec.default as u32,
                _ => unreachable!("SPECS só tem os sete campos acima"),
            }
        }
        config
    }
}

impl MusicConfig {
    /// Aplica só os campos presentes em `params` sobre `base`, devolvendo a
    /// configuração efetiva e quais campos vieram no pedido. Campo ausente é
    /// preservado: o `Configuration` do fornecedor é opcional e a UI manda
    /// atualizações parciais (`setConfiguration({gain,…})`, `4790de3e.js`),
    /// então zerar o que não veio apagaria o dispositivo escolhido.
    /// Campo desconhecido é recusado: aceitar `backgroundScale` ou um erro de
    /// digitação em silêncio faria o cliente achar que configurou algo.
    pub fn from_params(
        base: &MusicConfig,
        params: &Value,
    ) -> Result<(Self, Vec<&'static str>), RpcError> {
        let object = params.as_object().ok_or_else(|| {
            RpcError::invalid_params("music.configure espera um objeto com os parâmetros")
                .with_data("music-bad-params", json!({ "expected": "object" }))
        })?;
        let mut config = base.clone();
        let mut applied: Vec<&'static str> = Vec::new();

        for (key, value) in object {
            if key == "audio_device_id" {
                let id = value.as_str().ok_or_else(|| {
                    RpcError::invalid_params("audio_device_id espera uma string").with_data(
                        "music-param-type",
                        json!({ "field": "audio_device_id", "expected": "string" }),
                    )
                })?;
                config.audio_device_id = id.to_string();
                applied.push("audio_device_id");
                continue;
            }
            let spec = SPECS.iter().find(|spec| spec.field == key).ok_or_else(|| {
                RpcError::invalid_params(format!(
                    "parâmetro de música desconhecido: `{key}`; aceitos: {}",
                    FIELDS.join(", ")
                ))
                .with_data(
                    "music-unknown-field",
                    json!({ "field": key, "accepted": FIELDS }),
                )
            })?;
            let number = numeric(value, spec)?;
            match spec.field {
                "gain" => config.gain = number as f32,
                "tilt_factor" => config.tilt_factor = number as f32,
                "contrast_factor" => config.contrast_factor = number as f32,
                "release_factor" => config.release_factor = number as f32,
                "min_db" => config.min_db = number as f32,
                "max_db" => config.max_db = number as f32,
                "attack_frames" => config.attack_frames = number as u32,
                _ => unreachable!("SPECS só tem os sete campos acima"),
            }
            applied.push(spec.field);
        }
        Ok((config, applied))
    }

    /// Objeto JSON com os nomes do protocolo.
    pub fn to_json(&self) -> Value {
        json!({
            "audio_device_id": self.audio_device_id,
            "gain": self.gain,
            "tilt_factor": self.tilt_factor,
            "contrast_factor": self.contrast_factor,
            "release_factor": self.release_factor,
            "min_db": self.min_db,
            "max_db": self.max_db,
            "attack_frames": self.attack_frames,
        })
    }

    /// Metadados do contrato do fornecedor, para o cliente não precisar
    /// procurar o descritor.
    pub fn contract_json() -> Value {
        let params: Vec<Value> = SPECS
            .iter()
            .map(|spec| {
                json!({
                    "field": spec.field,
                    "min": spec.min,
                    "max": spec.max,
                    "default": spec.default,
                    "step": spec.step,
                    "type": match spec.kind { Kind::Float => "float", Kind::Integer => "int32" },
                })
            })
            .collect();
        json!({
            "service": "rhythm_analysis.RhythmAnalysisService",
            "configure": "Configure",
            "fixed": { "num_bands": VENDOR_NUM_BANDS, "fft_size": VENDOR_FFT_SIZE },
            "ui_only": ["backgroundScale"],
            "params": params,
        })
    }
}

/// Valida um número contra a faixa do fornecedor. Erro tipado carrega campo,
/// valor, mínimo e máximo para o cliente não precisar parsear a mensagem.
fn numeric(value: &Value, spec: &Spec) -> Result<f64, RpcError> {
    let number = value.as_f64().ok_or_else(|| {
        RpcError::invalid_params(format!("`{}` espera um número", spec.field)).with_data(
            "music-param-type",
            json!({ "field": spec.field, "expected": if spec.kind == Kind::Integer { "inteiro" } else { "número" } }),
        )
    })?;
    if !number.is_finite() {
        return Err(
            RpcError::invalid_params(format!("`{}` precisa ser finito", spec.field)).with_data(
                "music-param-type",
                json!({ "field": spec.field, "expected": "número finito" }),
            ),
        );
    }
    if spec.kind == Kind::Integer && number.fract() != 0.0 {
        return Err(
            RpcError::invalid_params(format!("`{}` espera um inteiro", spec.field)).with_data(
                "music-param-type",
                json!({ "field": spec.field, "expected": "inteiro", "value": number }),
            ),
        );
    }
    if number < spec.min || number > spec.max {
        return Err(RpcError::invalid_params(format!(
            "`{}` = {number} fora da faixa do fornecedor {}..={}",
            spec.field, spec.min, spec.max
        ))
        .with_data(
            "music-param-out-of-range",
            json!({
                "field": spec.field,
                "value": number,
                "min": spec.min,
                "max": spec.max,
            }),
        ));
    }
    Ok(number)
}

/// Estado guardado no daemon: configuração efetiva e se ela já foi aplicada
/// por alguém (distinguir "padrão" de "configurada com os mesmos valores").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicState {
    pub config: MusicConfig,
    pub configured: bool,
}

impl MusicState {
    /// `music.configure`: aplica defaults para o que faltou na primeira
    /// configuração e preserva o que já existe nas seguintes. Não toca
    /// hardware.
    pub fn configure(&mut self, params: &Value) -> Result<Value, RpcError> {
        let (config, applied) = MusicConfig::from_params(&self.config, params)?;
        self.config = config;
        self.configured = true;
        let kept: Vec<&'static str> = FIELDS
            .iter()
            .copied()
            .filter(|field| !applied.contains(field))
            .collect();
        Ok(json!({
            "configured": true,
            "config": self.config.to_json(),
            "fields_applied": applied,
            "fields_kept": kept,
            "writes": 0,
            "contract": MusicConfig::contract_json(),
        }))
    }

    /// `music.read`: configuração efetiva, sem alterar estado.
    pub fn read(&self) -> Value {
        json!({
            "configured": self.configured,
            "config": self.config.to_json(),
            "contract": MusicConfig::contract_json(),
        })
    }
}

/// Chaves que o `music.configure` aceita, para mensagens de ajuda.
pub fn accepted_fields() -> Vec<&'static str> {
    FIELDS.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(map: Value) -> Value {
        map
    }

    /// Aplica sobre os padrões, como a primeira configuração de um cliente.
    fn apply(params: Value) -> Result<(MusicConfig, Vec<&'static str>), RpcError> {
        MusicConfig::from_params(&MusicConfig::default(), &params)
    }

    #[test]
    fn defaults_match_the_vendor_slider_table() {
        let config = MusicConfig::default();
        assert_eq!(config.audio_device_id, "");
        assert_eq!(config.gain, 10.0);
        assert_eq!(config.tilt_factor, 0.5);
        assert_eq!(config.contrast_factor, 2.0);
        assert_eq!(config.release_factor, 0.85);
        assert_eq!(config.min_db, -60.0);
        assert_eq!(config.max_db, 0.0);
        assert_eq!(config.attack_frames, 5);
        assert_eq!(VENDOR_NUM_BANDS, 32);
        assert_eq!(VENDOR_FFT_SIZE, 512);
    }
    #[test]
    fn empty_object_applies_every_vendor_default() {
        let (config, applied) = apply(json!({})).expect("vazio é válido");
        assert_eq!(config, MusicConfig::default());
        assert!(applied.is_empty(), "nada foi enviado, nada foi 'aplicado'");
    }

    #[test]
    fn each_param_accepts_its_minimum_and_maximum() {
        for spec in SPECS {
            for bound in [spec.min, spec.max] {
                let key = spec.field;
                let value = if spec.kind == Kind::Integer {
                    json!(bound as i64)
                } else {
                    json!(bound)
                };
                let (config, applied) = apply(params(json!({ key: value })))
                    .unwrap_or_else(|err| panic!("{} = {bound} deveria passar: {err}", spec.field));
                assert_eq!(applied, vec![spec.field]);
                let stored = config.to_json()[spec.field]
                    .as_f64()
                    .expect("número no JSON");
                assert!((stored - bound).abs() < 1e-6, "{} = {bound}", spec.field);
            }
        }
    }

    #[test]
    fn each_param_rejects_outside_its_range_with_a_typed_error() {
        for spec in SPECS {
            let delta = if spec.kind == Kind::Integer { 1.0 } else { 0.5 };
            for outside in [spec.min - delta, spec.max + delta] {
                let value = if spec.kind == Kind::Integer {
                    json!(outside as i64)
                } else {
                    json!(outside)
                };
                let err = apply(params(json!({ spec.field: value })))
                    .expect_err("fora da faixa deve ser recusado");
                assert_eq!(err.code, -32602, "{}", spec.field);
                let data = err.data.expect("data tipado");
                assert_eq!(data["kind"], "music-param-out-of-range", "{}", spec.field);
                assert_eq!(data["field"], spec.field);
                assert_eq!(data["min"], spec.min);
                assert_eq!(data["max"], spec.max);
                assert!(data["value"].is_number(), "{}", spec.field);
            }
        }
    }

    #[test]
    fn attack_frames_is_int32_and_rejects_fractions() {
        let err = apply(params(json!({ "attack_frames": 5.5 })))
            .expect_err("fracionário deve ser recusado");
        assert_eq!(err.data.expect("data")["kind"], "music-param-type");
    }

    #[test]
    fn unknown_field_is_rejected_instead_of_ignored() {
        let err = apply(params(json!({ "backgroundScale": 50 })))
            .expect_err("campo só da UI não pertence ao Configure");
        let data = err.data.expect("data");
        assert_eq!(data["kind"], "music-unknown-field");
        assert_eq!(data["field"], "backgroundScale");
    }

    #[test]
    fn partial_update_keeps_defaults_for_the_rest() {
        let (config, applied) = apply(params(json!({ "gain": 12, "max_db": -3 }))).unwrap();
        assert_eq!(applied, vec!["gain", "max_db"]);
        assert_eq!(config.gain, 12.0);
        assert_eq!(config.max_db, -3.0);
        assert_eq!(config.tilt_factor, 0.5, "não enviado → padrão");
        assert_eq!(config.attack_frames, 5);
    }

    #[test]
    fn a_second_partial_update_preserves_what_the_first_set() {
        let mut state = MusicState::default();
        state
            .configure(&params(
                json!({ "audio_device_id": "alsa.monitor", "gain": 12 }),
            ))
            .expect("primeira");
        state
            .configure(&params(json!({ "tilt_factor": 0.7 })))
            .expect("segunda");
        assert_eq!(state.config.audio_device_id, "alsa.monitor");
        assert_eq!(state.config.gain, 12.0, "gain não pode voltar ao padrão");
        assert_eq!(state.config.tilt_factor, 0.7);
    }

    #[test]
    fn state_reports_configured_and_reads_back() {
        let mut state = MusicState::default();
        assert_eq!(state.read()["configured"], false);
        let reply = state
            .configure(&params(json!({ "release_factor": 0.9 })))
            .expect("válido");
        assert_eq!(reply["configured"], true);
        assert_eq!(reply["writes"], 0);
        assert_eq!(reply["fields_applied"], json!(["release_factor"]));
        assert_eq!(state.read()["configured"], true);
        let release = state.read()["config"]["release_factor"]
            .as_f64()
            .expect("número");
        assert!((release - 0.9).abs() < 1e-6);
        assert_eq!(state.read()["config"]["gain"].as_f64(), Some(10.0));
    }

    #[test]
    fn non_object_params_are_rejected() {
        let err = apply(json!([1, 2])).expect_err("array não é objeto");
        assert_eq!(err.data.expect("data")["kind"], "music-bad-params");
    }

    #[test]
    fn contract_lists_all_eight_fields() {
        let contract = MusicConfig::contract_json();
        let fields: Vec<&str> = contract["params"]
            .as_array()
            .expect("params")
            .iter()
            .map(|param| param["field"].as_str().expect("field"))
            .collect();
        assert_eq!(fields.len(), 7);
        for field in [
            "gain",
            "tilt_factor",
            "contrast_factor",
            "release_factor",
            "min_db",
            "max_db",
            "attack_frames",
        ] {
            assert!(fields.contains(&field), "falta {field}");
        }
        assert_eq!(contract["fixed"]["num_bands"], 32);
    }
}
