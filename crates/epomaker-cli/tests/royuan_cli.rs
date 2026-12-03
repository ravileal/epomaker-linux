//! O ciclo ROYUAN pelo binário, no backend simulado (`EPOMAKER_SIM=1`).
//!
//! Prova o roteamento: `backup`, `restore`, `diff` e `apply` de uma placa
//! ROYUAN usam o modelo de regiões, o arquivo tem `per_key_lighting`, e a
//! linha `caminho: …` diz qual caminho rodou. O caminho de páginas antigo
//! continua existindo atrás de `--legacy-pages`, e é testado no mesmo lugar.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use epomaker_registry::{Family as RegistryFamily, Registry};

const BIN: &str = env!("CARGO_BIN_EXE_epomaker");

/// Linhas sem família que o par pode carregar sem quebrar o teste, nomeadas.
///
/// O catálogo do fornecedor tem 135 linhas que não resolvem para protocolo
/// nenhum (dívida do gerador, fora desta crate). Elas *não* são ignoradas: o par
/// que o teste exercita declara aqui cada linha extra que carrega, e
/// [`require_pair`] reprova com o nome de qualquer outra. Quando o gerador
/// resolver a família dessa linha, a entrada sai e o teste fica mais estrito.
const KNOWN_UNRESOLVED_AT: &[((u16, u16), &[&str])] =
    &[((0x3151, 0x5009), &["yc3121_fibo75_soc_hall_8k"])];

/// productNum que hoje repetem no catálogo. É dívida de dado do gerador: as 59
/// linhas curadas e as 1.283 do fornecedor descrevem o mesmo aparelho em duas
/// linhas (e há par USB trocado entre elas). A lista é fechada de propósito —
/// um id novo em duplicidade reprova, e um id que deixe de duplicar também,
/// para a lista só encolher com intenção.
const KNOWN_PRODUCT_NUM_COLLISIONS: &[u32] = &[
    954, 1041, 1350, 1955, 2049, 2261, 2375, 2465, 2520, 2666, 2762, 2895, 2959, 3059, 3152, 3223,
    3303, 3365, 3417, 3455, 3518, 3573, 3613, 3692, 3703, 3830, 3919, 3961, 4230,
];

/// Identidades `(vendorId, productId, productNum)` repetidas — a chave que
/// `Registry::by_device_id` usa, porque o vendor identifica o aparelho pelo
/// productNum e um receptor 2.4G compartilha o par USB entre modelos.
const KNOWN_IDENTITY_COLLISIONS: &[u32] = &[
    954, 1041, 1350, 1955, 2049, 2261, 2520, 2666, 2762, 2895, 2959, 3059, 3152, 3223, 3303, 3365,
    3417, 3455, 3518, 3573, 3692, 3703, 3830, 3919, 3961, 4230,
];

/// Quantas linhas do catálogo não resolvem para família nenhuma hoje.
///
/// Caiu de 1.281 para 135 quando `tools/gen-family-mapping.py` passou a derivar
/// o mapa do campo `protoFamily` do catálogo: 1.303 entradas (gen2 945, yc500
/// 130, ch585 155, pan1080 71, oem-sdk 2). Subir é regressão; descer exige
/// atualizar o pin aqui, de propósito.
const KNOWN_UNRESOLVED_MODELS: usize = 135;

/// Os nomes que ainda ficam sem família, sem repetição e já em ordem.
///
/// O número sozinho deixaria um nome trocado passar: se um modelo resolve e
/// outro entra na mesma rodada, a contagem não muda mas a dívida real mudou.
/// Por isso a lista é fechada — nome novo, ou nome que deixou de faltar, só
/// passa com este pin atualizado.
const KNOWN_UNRESOLVED_NAMES: &[&str] = &[
    "commonDgCh585", "dangle_pan1080_g182_hwtzc28_3395_1k_8k", "dangle_pan1080_g182_zc21_3311",
    "dangle_pan1080_g182_zc28_3395_b", "dangle_pan1080_g63b_3950_hwt_1k_8k", "dangle_pan1080_g72_3950_1k_8k_2m",
    "mouse_m11b_3950_8k_8k", "mouse_pan1076_g59b_3104", "mouse_pan1076_io11pro",
    "mouse_pan1076_io11pro52", "mouse_pan1076_jy_m682_3311", "mouse_pan1076_kxo_1k_1k_3m",
    "mouse_pan1076_m11_3311", "mouse_pan1076_ms302_1k_1k_3m", "mouse_pan1076_xmg06_3311",
    "mouse_pan1076_yyx0082_3311", "mouse_pan1076_yyx_018_3311", "mouse_pan1076_yyx_018_s205",
    "mouse_pan1080_YYX008_2_3950_1k_8k_3m", "mouse_pan1080_fl_g72_3950_1k_8k_2m", "mouse_pan1080_frm_f9_1k_3311",
    "mouse_pan1080_frm_f9b_1k_3311", "mouse_pan1080_fuling_ag68k_3395_2m_1k_1k", "mouse_pan1080_g062_zc01_3104",
    "mouse_pan1080_g16_3395_1k_1k", "mouse_pan1080_g182_ajazz_3395_1k_8k", "mouse_pan1080_g182_ajazz_screen3950_1k_8k",
    "mouse_pan1080_g182_daxaprow2_3395_1k_8k", "mouse_pan1080_g182_fwd_zc21_3311", "mouse_pan1080_g182_hwt_zc21_3311",
    "mouse_pan1080_g182_hwt_zc28_3395_b_1k_8k", "mouse_pan1080_g182_hwtzc28_3395_1k_8k", "mouse_pan1080_g182_snxzc28_3395_8k_8k",
    "mouse_pan1080_g182_zc28_3950_screen_8k_8k", "mouse_pan1080_g59", "mouse_pan1080_g62_3395_1k_8k",
    "mouse_pan1080_g62_3950_d_screen_1k_8k_3m", "mouse_pan1080_g62_aj159_3950_1k_8k_3m", "mouse_pan1080_g62_aj159_apex_3955_1k_8k_3m",
    "mouse_pan1080_g62_meetion3395_1k_8k", "mouse_pan1080_g62_screen_1k_8k", "mouse_pan1080_g63_1k_8k",
    "mouse_pan1080_g63_4k", "mouse_pan1080_g68b_3395_8k_8k", "mouse_pan1080_g72_3950_1k_8k",
    "mouse_pan1080_g86e_3950_1k_8k", "mouse_pan1080_g86g_3395_1k_8k_2m", "mouse_pan1080_io11pro",
    "mouse_pan1080_io11pro52", "mouse_pan1080_io11promax_3399", "mouse_pan1080_jy_m682_3395_1k_8k",
    "mouse_pan1080_keb_m607pro_3395_1k_8k", "mouse_pan1080_ksn_m607_3950_1k_8k", "mouse_pan1080_lw101_3395_8k_8k",
    "mouse_pan1080_m513_3395_1k_8k", "mouse_pan1080_m660_3212", "mouse_pan1080_m660_s203",
    "mouse_pan1080_m680b_3212", "mouse_pan1080_m8_3311", "mouse_pan1080_r2b_3950_1k_8k",
    "mouse_pan1080_xmg05_1k_8k_3395", "mouse_pan1080_xmg_g16b_3395_1k_8k", "mouse_pan1080_zmd_xm_3311_1k_1k_3m",
    "mouse_r3_1k_8k", "mouse_ry6601_qfn48_g33_yj_zc5_3315_1k_1k", "mouse_ry6601_qfn48_ms305_zero3_3311_1k_1k_3m",
    "mouse_ry6601_qfn48_ms306zero1_3311_1k_3m", "mouse_ry6601_qfn48_yyx_r3_3395_3m_1k_8k", "mouse_x3_8k",
    "mouse_xm_ms301_1k_1k_3m", "pan1076_m682b_3311_1k_1k_2m", "pan1076_yyx_018_3311_d_1k_1k",
    "pan1080_g182aj3311zc21_1k_1k_3311_3m", "pan1080_g63b_3950_hwt_1k_8k", "pan1086_chaorun_ach105_3m",
    "pan1086_k77_n98_3m", "pan1086_ousaide_dk218_3m_rgb_kb", "pan1086_spm_pl108w_soc",
    "pan1086_youxiang_k60s_k60_3m", "ry5088_0005_osd_he61_uk_3m_8k_1k", "ry5088_dyh_1m_8k_ry1049e",
    "ry5088_dyh_cz61_dm_8k", "ry5088_dyh_h60_pro_8k_1k_3m", "ry5088_dyh_uk_1m_8k_ry1049e",
    "ry5088_fl_k2402_3m_8k_8k", "ry5088_hf_kf109_1m_8k", "ry5088_jk_tk75v5_8k",
    "ry5088_k2505_8k_8k", "ry5088_k2505he_ua_1m_8k", "ry5088_k2506he_c_3m_8k_8k",
    "ry5088_mhx_cnc60_1m_8k", "ry5088_mjk_mineral02_8k_8k", "ry5088_mk666_soc_8k_002",
    "ry5088_qd_xxy_st_mks82_3m_8k_8k", "ry5088_qd_xxy_st_mks98b_3m_8k_8k", "ry5088_sg8995_3m_8k_1k",
    "ry5088_sg_9004_uk_1m_8k", "ry5088_sg_9006_b_1m_8k", "ry5088_sg_sg9015_1m_8k",
    "ry5088_sg_zyl_sg9097_a_1m_8k", "ry5088_x78rt001_mag75_8k_dm", "ry5088_xgh_alice69_3m_8k",
    "ry5088_zdm_beat68_v2_zero_1m_8k", "ry5088_zdm_beat68_v2_zero_3m_8k", "ry5088_zdm_beat75v2_8k_dm",
    "ry5088_zdm_k980_8k_1k", "ry6602_dj_ak8753c_2m_1k_1k", "ry6602_nbd_mk25101_3m_1k_1k",
    "ry6602_qn_nj98ep_v2_3m_1k", "ry6609_zmd_x87_8k_8k_3m", "yc3121_youxiang_k80c_1m_1k_ry1049e",
    "yc3121_yzi_mk825_soc_uk", "yc3123_dj_ak8752b_soc", "yc3123_k2505_1m_1k_soc",
    "yc3123_k2505_3m_1k_soc", "yc3123_sg8995_3m_1k_soc", "yc3123_youxiang_k81_eq_wk_81_3m_1k",
    "yc500_kiiboom81_soc",
];

/// Uma linha do catálogo do ponto de vista da unicidade.
#[derive(Debug, Clone)]
struct CatalogueRow {
    name: String,
    vendor_id: u16,
    product_id: u16,
    product_num: Option<u32>,
    family: RegistryFamily,
}

fn row(
    name: &str,
    vendor_id: u16,
    product_id: u16,
    product_num: Option<u32>,
    family: RegistryFamily,
) -> CatalogueRow {
    CatalogueRow {
        name: name.to_string(),
        vendor_id,
        product_id,
        product_num,
        family,
    }
}

fn catalogue() -> Vec<CatalogueRow> {
    Registry::embedded()
        .devices()
        .iter()
        .map(|device| CatalogueRow {
            name: device.label().to_string(),
            vendor_id: device.vendor_id,
            product_id: device.product_id,
            product_num: device.product_num,
            family: device.family(),
        })
        .collect()
}

/// Família de um par USB e as linhas do par que não resolvem.
///
/// Duas famílias no mesmo par é erro, não empate: escolher uma delas é gravar
/// com a tabela de opcodes da outra. Nenhuma família resolvida também é erro.
fn pair_identity(rows: &[(&str, RegistryFamily)]) -> Result<(RegistryFamily, Vec<String>), String> {
    let mut families: Vec<RegistryFamily> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for (name, family) in rows {
        if *family == RegistryFamily::Unknown {
            unresolved.push((*name).to_string());
        } else if !families.contains(family) {
            families.push(*family);
        }
    }
    match families.as_slice() {
        [only] => Ok((*only, unresolved)),
        [] => Err("par sem família: nenhum registro resolve para um protocolo".to_string()),
        many => Err(format!(
            "par ambíguo: {}",
            many.iter()
                .map(|family| format!("{family:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Par utilizável: uma família só e nenhuma surpresa. Linha sem família passa
/// apenas se estiver nomeada em `debt`; qualquer outra reprova com o próprio
/// nome. É esta asserção que impede o helper de ficar mais frouxo que o dado.
fn require_pair(rows: &[(&str, RegistryFamily)], debt: &[&str]) -> RegistryFamily {
    let (family, unresolved) = pair_identity(rows).unwrap_or_else(|fault| panic!("{fault}"));
    let mut named = unresolved.clone();
    named.sort_unstable();
    let mut expected: Vec<&str> = debt.to_vec();
    expected.sort_unstable();
    assert_eq!(
        named, expected,
        "registros sem família no par: {named:?}; dívida declarada: {expected:?}"
    );
    family
}

fn known_unresolved(vendor_id: u16, product_id: u16) -> &'static [&'static str] {
    KNOWN_UNRESOLVED_AT
        .iter()
        .find(|((vid, pid), _)| *vid == vendor_id && *pid == product_id)
        .map(|(_, names)| *names)
        .unwrap_or(&[])
}

/// Par USB que o catálogo resolve para uma única família — o mesmo critério de
/// `Board::from_registry_with_family` (par com fio ou par do receptor 2.4G).
///
/// Fixar VID/PID no teste envelhece rápido: o catálogo é reconstruído a partir
/// dos registros do vendor e um par que ontem era só gen2 hoje pode virar só
/// yc500 (ou ambíguo). Aqui a placa é procurada no próprio catálogo, mas só
/// vale o par em que *todos* os registros resolvem para a mesma família; um par
/// com segunda família, ou com linha sem família fora da dívida declarada,
/// reprova em vez de ser descartado em silêncio.
fn unique_board(want: RegistryFamily) -> (String, String) {
    let registry = Registry::embedded();
    let mut pairs: Vec<(u16, u16)> = Vec::new();
    for device in registry.devices() {
        pairs.push((device.vendor_id, device.product_id));
        if let (Some(vid), Some(pid)) = (device.wireless_vendor_id, device.wireless_product_id) {
            pairs.push((vid, pid));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();

    let rows_of = |vid: u16, pid: u16| -> Vec<(&str, RegistryFamily)> {
        registry
            .by_usb_ids(vid, pid)
            .iter()
            .map(|record| (record.label(), record.family()))
            .collect()
    };

    let mut candidates: Vec<(usize, u16, u16)> = Vec::new();
    for (vid, pid) in pairs {
        let rows = rows_of(vid, pid);
        if rows.is_empty() {
            continue;
        }
        if let Ok((family, _)) = pair_identity(&rows) {
            if family == want {
                candidates.push((rows.len(), vid, pid));
            }
        }
    }
    // Menos linhas primeiro, depois o menor par: escolha determinística.
    candidates.sort_unstable();
    let (_, vid, pid) = *candidates
        .first()
        .unwrap_or_else(|| panic!("o catálogo não tem nenhum par que resolva só para {want:?}"));
    // O par escolhido passa pelo mesmo crivo estrito dos testes negativos: se a
    // segunda família ou a linha sem família aparecer, o pânico traz o nome.
    assert_eq!(
        require_pair(&rows_of(vid, pid), known_unresolved(vid, pid)),
        want,
        "o par {vid:04x}:{pid:04x} tem de resolver só para {want:?}"
    );
    (format!("{vid:04x}"), format!("{pid:04x}"))
}

fn gen2_board() -> (&'static str, &'static str) {
    static PAIR: OnceLock<(String, String)> = OnceLock::new();
    let pair = PAIR.get_or_init(|| unique_board(RegistryFamily::RoyuanGen2));
    (pair.0.as_str(), pair.1.as_str())
}

fn yc500_board() -> (&'static str, &'static str) {
    static PAIR: OnceLock<(String, String)> = OnceLock::new();
    let pair = PAIR.get_or_init(|| unique_board(RegistryFamily::RoyuanYc500));
    (pair.0.as_str(), pair.1.as_str())
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("epomaker-royuan-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("diretório de teste");
    dir
}

fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN)
        .env("EPOMAKER_SIM", "1")
        .env("EPOMAKER_BACKUP_DIR", dir)
        .env_remove("EPOMAKER_LEGACY_PAGES")
        .args(args)
        .output()
        .expect("executar epomaker");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn archived(dir: &Path, ids: (&str, &str)) -> PathBuf {
    dir.join(format!("{}-{}.epbk", ids.0, ids.1))
}

fn safety_file(ids: (&str, &str)) -> String {
    format!("{}-{}.pre-write.ops.json", ids.0, ids.1)
}

#[test]
fn a_royuan_backup_goes_through_the_region_model_with_per_key() {
    let gen2 = gen2_board();
    let dir = scratch("backup");
    let backup = dir.join("gen2.json");
    let (code, out, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {out}\n{err}");
    assert!(
        out.contains("caminho: região (ROYUAN gen2 — per_key_lighting incluída no arquivo)"),
        "{out}"
    );
    assert!(out.contains("6 regiões, 6 suportadas"), "{out}");

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    assert_eq!(json["family"], serde_json::json!("royuan-gen2"));
    let regions = json["regions"].as_array().expect("regiões");
    assert_eq!(regions.len(), 6);
    let per_key = regions
        .iter()
        .find(|dump| dump["kind"] == serde_json::json!("per_key_lighting"))
        .expect("per_key_lighting no arquivo");
    assert_eq!(per_key["status"], serde_json::json!("supported"));
    assert_eq!(
        per_key["bytes"].as_array().expect("bytes").len(),
        378,
        "126 teclas × 3 bytes"
    );
}

#[test]
fn restore_and_diff_round_trip_the_royuan_regions() {
    let gen2 = gen2_board();
    let dir = scratch("restore");
    let backup = dir.join("gen2.json");
    let (code, _, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {err}");

    // Plano (sem --yes): nada de arquivo de segurança.
    let (code, out, err) = run(
        &dir,
        &[
            "restore",
            &backup.to_string_lossy(),
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
        ],
    );
    assert_eq!(code, 0, "restore --plan: {out}\n{err}");
    assert!(out.contains("região per_key_lighting"), "{out}");
    assert!(out.contains("nenhum byte foi enviado"), "{out}");
    assert!(!dir.join(safety_file(gen2)).exists());

    // Aplicado, e de novo (idempotente).
    for round in 0..2 {
        let (code, out, err) = run(
            &dir,
            &[
                "restore",
                &backup.to_string_lossy(),
                gen2.0,
                gen2.1,
                "--family",
                "gen2",
                "--yes",
            ],
        );
        assert_eq!(code, 0, "restore {round}: {out}\n{err}");
        assert!(out.contains("caminho: região (ROYUAN gen2)"), "{out}");
        assert!(out.contains("restore por região"), "{out}");
        assert!(
            out.contains("macros           restaurada e conferida"),
            "macros tem de aparecer conferida no relatório: {out}"
        );
        assert!(
            out.contains("veredito:") && out.contains("restore completo"),
            "{out}"
        );
        assert!(dir.join(safety_file(gen2)).exists());
    }

    let (code, out, err) = run(
        &dir,
        &[
            "diff",
            &backup.to_string_lossy(),
            &archived(&dir, gen2).to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "diff: {out}\n{err}");
    assert!(out.contains("nenhuma mudança semântica"), "{out}");
    assert!(out.contains("6 região(ões)"), "{out}");
}

#[test]
fn apply_on_a_royuan_board_uses_the_region_keymap() {
    let yc500 = yc500_board();
    let dir = scratch("apply");
    let backup = dir.join("yc500.json");
    let (code, _, err) = run(
        &dir,
        &[
            "backup",
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup: {err}");

    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
        ],
    );
    assert_eq!(code, 0, "apply dry: {out}\n{err}");
    assert!(out.contains("dry-run: nada foi escrito"), "{out}");
    assert!(out.contains("região keymap_layers"), "{out}");

    let (code, out, err) = run(
        &dir,
        &[
            "apply",
            "--keymap",
            "base:5:hid:04",
            "--backup",
            &backup.to_string_lossy(),
            yc500.0,
            yc500.1,
            "--family",
            "yc500",
            "--yes",
        ],
    );
    assert_eq!(code, 0, "apply: {out}\n{err}");
    assert!(out.contains("apply por região aplicado"), "{out}");
    assert!(out.contains("1 escrita(s)"), "{out}");
    assert!(out.contains("caminho: região (ROYUAN yc500)"), "{out}");
    // O apply toca só `keymap_layers`; a cor por tecla do arquivo continua lá.
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).expect("backup")).expect("json");
    let per_key = json["regions"]
        .as_array()
        .expect("regiões")
        .iter()
        .find(|dump| dump["kind"] == serde_json::json!("per_key_lighting"))
        .expect("per_key_lighting preservada");
    assert_eq!(per_key["bytes"].as_array().expect("bytes").len(), 378);
}

#[test]
fn the_legacy_page_path_still_runs_and_says_so() {
    let gen2 = gen2_board();
    let dir = scratch("legacy");
    let backup = dir.join("legacy.epbk");
    let (code, out, err) = run(
        &dir,
        &[
            "backup",
            gen2.0,
            gen2.1,
            "--family",
            "gen2",
            "--legacy-pages",
            "--out",
            &backup.to_string_lossy(),
        ],
    );
    assert_eq!(code, 0, "backup legado: {out}\n{err}");
    assert!(
        out.contains("caminho: página ROYUAN (legado — sem per_key_lighting)"),
        "{out}"
    );
    assert!(out.contains("resumo:"), "{out}");
    let text = fs::read_to_string(&backup).expect("backup legado");
    assert!(
        !text.contains("per_key_lighting"),
        "o caminho legado não captura a cor por tecla"
    );
}

#[test]
fn the_capture_plan_names_every_royuan_region() {
    let gen2 = gen2_board();
    let dir = scratch("plan");
    let (code, out, err) = run(
        &dir,
        &["backup", gen2.0, gen2.1, "--family", "gen2", "--plan"],
    );
    assert_eq!(code, 0, "{out}\n{err}");
    for region in [
        "identity",
        "keymap_layers",
        "lighting",
        "macros",
        "per_key_lighting",
        "settings",
    ] {
        assert!(out.contains(&format!("região {region}")), "{region}: {out}");
    }
    assert!(out.contains("0x8c LOAD_CUSTOM_LAYER"), "{out}");
    assert!(out.contains("0x0c SAVE_CUSTOM_LAYER"), "{out}");
}

// --- Unicidade do catálogo: o que o helper exige, provado por fixture -------

fn duplicate_product_nums(rows: &[CatalogueRow]) -> Vec<(u32, Vec<String>)> {
    let mut groups: Vec<(u32, Vec<String>)> = Vec::new();
    for row in rows {
        let Some(id) = row.product_num else { continue };
        match groups.iter_mut().find(|(slot, _)| *slot == id) {
            Some((_, names)) => names.push(row.name.clone()),
            None => groups.push((id, vec![row.name.clone()])),
        }
    }
    groups.retain(|(_, names)| names.len() > 1);
    groups.sort_by_key(|(id, _)| *id);
    groups
}

/// A chave que `Registry::by_device_id` usa: o vendor identifica o aparelho
/// pelo productNum, não pelo par USB.
fn duplicate_identities(rows: &[CatalogueRow]) -> Vec<(u32, Vec<String>)> {
    let mut groups: Vec<((u16, u16, u32), Vec<String>)> = Vec::new();
    for row in rows {
        let Some(id) = row.product_num else { continue };
        let key = (row.vendor_id, row.product_id, id);
        match groups.iter_mut().find(|(slot, _)| *slot == key) {
            Some((_, names)) => names.push(row.name.clone()),
            None => groups.push((key, vec![row.name.clone()])),
        }
    }
    groups.retain(|(_, names)| names.len() > 1);
    groups.sort_by_key(|(key, _)| key.2);
    groups
        .into_iter()
        .map(|(key, names)| (key.2, names))
        .collect()
}

fn describe(groups: &[(u32, Vec<String>)]) -> String {
    groups
        .iter()
        .map(|(id, names)| format!("{id}: {}", names.join(" × ")))
        .collect::<Vec<_>>()
        .join("; ")
}

fn assert_unique_product_nums(rows: &[CatalogueRow]) {
    let duplicates = duplicate_product_nums(rows);
    assert!(
        duplicates.is_empty(),
        "productNum repetido: {}",
        describe(&duplicates)
    );
}

/// Duas famílias no mesmo par USB não podem virar uma escolha: isso é gravar
/// com a tabela de opcodes da outra placa.
#[test]
#[should_panic(expected = "par ambíguo: RoyuanGen2, RoyuanYc500")]
fn two_families_on_the_same_pair_collide_instead_of_picking_one() {
    require_pair(
        &[
            ("EPOMAKER HE65 V2 TMR", RegistryFamily::RoyuanGen2),
            ("EPOMAKER HE75 V2 TMR", RegistryFamily::RoyuanYc500),
        ],
        &[],
    );
}

/// Registro sem família é reportado pelo nome; não entra como se não existisse.
#[test]
#[should_panic(expected = "yc3121_fibo75_soc_hall_8k")]
fn a_record_without_a_family_is_named_instead_of_skipped() {
    require_pair(
        &[
            ("KiiBOOM Cybrix 29", RegistryFamily::RoyuanGen2),
            ("yc3121_fibo75_soc_hall_8k", RegistryFamily::Unknown),
        ],
        &[],
    );
}

/// Um par com linha sem família só passa quando a linha está declarada.
#[test]
fn a_declared_unresolved_line_is_the_only_one_tolerated() {
    let rows = [
        ("KiiBOOM Cybrix 29", RegistryFamily::RoyuanGen2),
        ("yc3121_fibo75_soc_hall_8k", RegistryFamily::Unknown),
    ];
    assert_eq!(
        require_pair(&rows, &["yc3121_fibo75_soc_hall_8k"]),
        RegistryFamily::RoyuanGen2
    );
}

/// Dois registros com o mesmo productNum colidem por identidade.
#[test]
#[should_panic(
    expected = "productNum repetido: 3417: EPOMAKER HE65 V2 TMR × ry5088_MLCY_EPOMAKERHE65Pro"
)]
fn two_rows_with_the_same_product_num_collide() {
    assert_unique_product_nums(&[
        row(
            "EPOMAKER HE65 V2 TMR",
            0x3151,
            0x5030,
            Some(3417),
            RegistryFamily::RoyuanGen2,
        ),
        row(
            "ry5088_MLCY_EPOMAKERHE65Pro",
            0x3151,
            0x5030,
            Some(3417),
            RegistryFamily::RoyuanGen2,
        ),
    ]);
}

/// O par que os testes de CLI usam passa pelo crivo estrito: uma família só e,
/// quando há linha sem família, ela está nomeada na dívida declarada.
#[test]
fn the_pair_the_cli_tests_use_has_exactly_one_family() {
    let registry = Registry::embedded();
    for (want, pair) in [
        (RegistryFamily::RoyuanGen2, gen2_board()),
        (RegistryFamily::RoyuanYc500, yc500_board()),
    ] {
        let vid = u16::from_str_radix(pair.0, 16).expect("vid");
        let pid = u16::from_str_radix(pair.1, 16).expect("pid");
        let rows: Vec<(&str, RegistryFamily)> = registry
            .by_usb_ids(vid, pid)
            .iter()
            .map(|record| (record.label(), record.family()))
            .collect();
        assert_eq!(
            require_pair(&rows, known_unresolved(vid, pid)),
            want,
            "{vid:04x}:{pid:04x}"
        );
    }
}

/// O catálogo colide onde o gerador ainda duplica linha, e em nenhum outro
/// lugar. As colisões estão listadas por id e nomeadas por extenso na falha:
/// são dado a corrigir no gerador, não licença para o teste afrouxar.
#[test]
fn the_catalogue_only_collides_where_the_generator_duplicates_rows() {
    let rows = catalogue();
    assert_eq!(rows.len(), 1342, "1.283 do fornecedor + 59 curadas");
    assert_eq!(
        rows.iter().filter(|row| row.product_num.is_some()).count(),
        1322,
        "productNum presentes"
    );

    let by_product_num = duplicate_product_nums(&rows);
    let product_nums: Vec<u32> = by_product_num.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        product_nums,
        KNOWN_PRODUCT_NUM_COLLISIONS,
        "colisões de productNum: {}",
        describe(&by_product_num)
    );

    let by_identity = duplicate_identities(&rows);
    let identities: Vec<u32> = by_identity.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        identities,
        KNOWN_IDENTITY_COLLISIONS,
        "identidades (vendorId:productId:productNum) repetidas: {}",
        describe(&by_identity)
    );
}

/// Nenhum modelo sem família pode aparecer sem ser contado e nomeado.
///
/// Hoje são 135 linhas (118 nomes distintos). A contagem pina o tamanho da
/// dívida e a lista pina quem são os devedores: as duas mudanças exigem editar
/// o pin de propósito, e o recado imprime todos os nomes que sobraram.
#[test]
fn models_without_a_family_are_counted_and_named() {
    let rows = catalogue();
    let mut unknown: Vec<&str> = rows
        .iter()
        .filter(|row| row.family == RegistryFamily::Unknown)
        .map(|row| row.name.as_str())
        .collect();
    unknown.sort_unstable();

    let mut distinct = unknown.clone();
    distinct.dedup();

    println!(
        "linhas sem família: {} ({} nomes distintos)",
        unknown.len(),
        distinct.len()
    );
    for name in &distinct {
        println!("  sem família: {name}");
    }

    assert_eq!(
        unknown.len(),
        KNOWN_UNRESOLVED_MODELS,
        "linhas sem família: {} — nomes: {distinct:?} — dado do gerador",
        unknown.len()
    );
    assert_eq!(
        distinct, KNOWN_UNRESOLVED_NAMES,
        "a lista de modelos sem família mudou sem atualizar o pin — nomes: {distinct:?}"
    );
}

/// A colisão real do catálogo é detectada: `3151:5030` responde por gen2
/// (HE65 V2, G84 HE) e por yc500 (HE75 V2 TMR, HE60 Wireless, HE108) ao mesmo
/// tempo, então o par nunca pode virar placa — e o teste vê isso.
#[test]
fn the_real_ambiguous_pair_is_rejected() {
    let registry = Registry::embedded();
    let rows: Vec<(&str, RegistryFamily)> = registry
        .by_usb_ids(0x3151, 0x5030)
        .iter()
        .map(|record| (record.label(), record.family()))
        .collect();
    let fault = pair_identity(&rows).expect_err("3151:5030 não tem família única");
    assert!(fault.contains("par ambíguo"), "{fault}");
    assert!(
        fault.contains("RoyuanGen2") && fault.contains("RoyuanYc500"),
        "{fault}"
    );
}
