//! # protocol-variants
//!
//! Resolvedor das **13 tabelas de opcodes** (`FEA_CMD_*`) que o EPOMAKER Driver v4
//! carrega em `resources/app/dist/js/*.js`.
//!
//! O problema que esta crate resolve: o mesmo nome de comando tem números
//! diferentes conforme o módulo de protocolo (variante de placa). Enviar o número
//! da variante errada não gera erro — escreve num registrador vivo do teclado
//! (por exemplo `FEA_CMD_SET_RESERT` = 1 na família RongYuan e 2 na família
//! PAN1080/YC; `FEA_CMD_SET_KBOPTION` = 9 numa e 6 na outra, onde 9 é
//! `SET_KEYMATRIX`). Por isso [`resolve`] devolve `Err(Ambiguous)` em vez de
//! escolher um número quando a variante não foi fixada.
//!
//! ## Dados
//!
//! `src/data.rs` é gerado por `tools/gen_artifacts.py` a partir de
//! `variants.json` (varredura dos 1681 chunks). Cada linha da tabela carrega
//! `(nome, opcode, "chunk.js::classe")` — o local exato da declaração, inclusive
//! quando o número é herdado de uma classe base em outro chunk.
//!
//! ## Uso
//!
//! ```
//! use protocol_variants::{opcode, resolve, variants, Resolution};
//!
//! // variante explícita: nunca ambíguo
//! assert_eq!(opcode("rongyuan-v1", "FEA_CMD_SET_RESERT"), Some(1));
//! assert_eq!(opcode("ms-pan1080", "FEA_CMD_SET_RESERT"), Some(2));
//!
//! // família inteira: só responde se todos os membros concordarem
//! assert_eq!(resolve("rongyuan-v1", "FEA_CMD_SET_RESERT").unwrap().opcode, 1);
//! assert!(resolve("rongyuan-v1", "FEA_CMD_GET_RF_VERSION").is_err());
//! # let _: Resolution = resolve("rongyuan-v1", "FEA_CMD_SET_RESERT").unwrap();
//! ```
//!
//! Nada aqui abre HID: é uma tabela estática + resolução.

use serde::Serialize;

mod data;

/// Uma variante de protocolo: um chunk do renderer e a tabela efetiva que ele usa
/// (já com a herança de classes resolvida).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Variant {
    /// Slug estável (ex.: `"rongyuan-v1"`). É o que [`opcode`] aceita.
    pub id: &'static str,
    /// Identificador de família; várias variantes compartilham o mesmo valor
    /// (é o que torna [`resolve`] potencialmente ambíguo).
    pub protocol_id: &'static str,
    /// Dialeto numérico: `rongyuan`, `pan1080`, `dongle` ou `boot`.
    pub dialect: &'static str,
    /// Família de modelos que herda desta tabela (texto humano).
    pub family: &'static str,
    /// Chunk que define a tabela (`1ce4de03.js` etc.).
    pub module: &'static str,
    /// Nome exportado pelo chunk (`C`, `CommonKbYc500`, ...).
    pub export_name: &'static str,
    /// Classe dona da tabela dentro do chunk.
    pub owner_class: &'static str,
    /// `(nome, opcode, chunk::classe que declarou)`.
    pub table: &'static [(&'static str, u16, &'static str)],
}

impl Variant {
    /// Opcode deste variante para `name`, se ele definir o comando.
    pub fn opcode(&self, name: &str) -> Option<u16> {
        self.table
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(_, op, _)| *op)
    }

    /// Onde o número foi lido (`chunk.js::classe`).
    pub fn declaration(&self, name: &str) -> Option<&'static str> {
        self.table
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(_, _, d)| *d)
    }

    /// Todos os nomes de comando desta variante, em ordem de tabela.
    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.table.iter().map(|(n, _, _)| *n)
    }
}

/// Um nome com mais de um número entre as variantes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Collision {
    pub command: &'static str,
    pub opcodes: Vec<u16>,
    /// `(variante, opcode)` para cada variante que define o nome.
    pub candidates: Vec<Candidate>,
}

/// Par (variante, número) usado em colisões e em erros de ambiguidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub variant: &'static str,
    pub opcode: u16,
}

/// Resultado de uma resolução bem-sucedida.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Resolved {
    pub opcode: u16,
    /// Variante representativa (a primeira que definiu o nome).
    pub variant: &'static Variant,
    /// Quantas variantes do escopo concordaram com este número.
    pub confirmed_by: usize,
}

/// Falhas de [`resolve`]. `Ambiguous` é o caso central: o chamador precisa
/// descobrir a placa antes de falar com ela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// Nenhuma variante com esse `id`/`protocol_id`.
    UnknownProtocol(String),
    /// A variante existe, mas não define esse comando.
    UnknownCommand {
        protocol_id: String,
        command: String,
    },
    /// O nome tem números diferentes dentro do escopo pedido.
    Ambiguous { command: String, candidates: Vec<Candidate> },
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ResolveError::UnknownProtocol(p) => write!(f, "variante desconhecida: {p}"),
            ResolveError::UnknownCommand { protocol_id, command } => {
                write!(f, "{command} não existe na variante {protocol_id}")
            }
            ResolveError::Ambiguous { command, candidates } => {
                write!(f, "{command} é ambíguo (")?;
                for (i, c) in candidates.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}={}", c.variant, c.opcode)?;
                }
                write!(f, ") — fixe a variante antes de enviar")
            }
        }
    }
}

impl std::error::Error for ResolveError {}

/// As 13 variantes, na ordem do bundle.
pub fn variants() -> &'static [Variant] {
    data::VARIANTS
}

/// Busca por slug exato.
pub fn variant(id: &str) -> Option<&'static Variant> {
    variants().iter().find(|v| v.id == id)
}

/// Opcode de `name` na variante `variant` (slug). `None` se a variante ou o
/// nome não existirem — nunca cai para outra variante.
pub fn opcode(variant: &str, name: &str) -> Option<u16> {
    self::variant(variant)?.opcode(name)
}

/// Todas as variantes que definem `name` (na ordem de [`variants`]).
pub fn variants_for_command(name: &str) -> Vec<&'static Variant> {
    variants()
        .iter()
        .filter(|v| v.opcode(name).is_some())
        .collect()
}

/// Números distintos que `name` assume entre as variantes, ordenados.
pub fn opcodes_for_command(name: &str) -> Vec<u16> {
    let mut v: Vec<u16> = variants()
        .iter()
        .filter_map(|x| x.opcode(name))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Todos os nomes de comando conhecidos, ordenados e sem repetição.
pub fn commands() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = variants()
        .iter()
        .flat_map(|x| x.commands())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Nomes que têm mais de um número entre as variantes (as 20 colisões).
pub fn collisions() -> Vec<Collision> {
    let mut out = Vec::new();
    for name in commands() {
        let opcodes = opcodes_for_command(name);
        if opcodes.len() > 1 {
            out.push(Collision {
                command: name,
                opcodes,
                candidates: variants_for_command(name)
                    .into_iter()
                    .map(|v| Candidate {
                        variant: v.id,
                        opcode: v.opcode(name).unwrap(),
                    })
                    .collect(),
            });
        }
    }
    out
}

/// Resolve `name` no escopo de `protocol_id`.
///
/// O escopo pode ser o slug de uma variante (`"ms-pan1080"`, sempre inequívoco)
/// ou o `protocol_id` de família (`"rongyuan-v1"`, com 3 membros). Se os membros
/// do escopo discordarem do número, devolve [`ResolveError::Ambiguous`] — **não
/// escolhe um**.
pub fn resolve(protocol_id: &str, name: &str) -> Result<Resolved, ResolveError> {
    let scoped: Vec<&'static Variant> = variants()
        .iter()
        .filter(|v| v.id == protocol_id || v.protocol_id == protocol_id)
        .collect();

    if scoped.is_empty() {
        return Err(ResolveError::UnknownProtocol(protocol_id.to_string()));
    }

    let hits: Vec<(&'static Variant, u16)> = scoped
        .iter()
        .filter_map(|v| v.opcode(name).map(|op| (*v, op)))
        .collect();

    if hits.is_empty() {
        return Err(ResolveError::UnknownCommand {
            protocol_id: protocol_id.to_string(),
            command: name.to_string(),
        });
    }

    let mut distinct: Vec<u16> = hits.iter().map(|(_, op)| *op).collect();
    distinct.sort_unstable();
    distinct.dedup();

    if distinct.len() > 1 {
        return Err(ResolveError::Ambiguous {
            command: name.to_string(),
            candidates: hits
                .iter()
                .map(|(v, op)| Candidate {
                    variant: v.id,
                    opcode: *op,
                })
                .collect(),
        });
    }

    Ok(Resolved {
        opcode: distinct[0],
        variant: hits[0].0,
        confirmed_by: hits.len(),
    })
}

/// Alias de [`Resolved`], exposto no doc-test.
pub type Resolution = Resolved;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_variants() {
        assert_eq!(variants().len(), 13);
    }

    #[test]
    fn variant_ids_are_unique() {
        let mut ids: Vec<&str> = variants().iter().map(|v| v.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids duplicados");
    }

    #[test]
    fn every_variant_has_module_and_table() {
        for v in variants() {
            assert!(v.module.ends_with(".js"), "{} sem chunk", v.id);
            assert!(!v.table.is_empty(), "{} com tabela vazia", v.id);
            assert!(!v.owner_class.is_empty(), "{} sem classe", v.id);
        }
    }

    #[test]
    fn opcodes_fit_in_one_byte() {
        // O frame é 9 bytes e o opcode ocupa frame[0]: >255 seria outra coisa.
        for v in variants() {
            for (name, op, _) in v.table {
                assert!(*op <= 255, "{}={} não cabe em um byte", name, op);
            }
        }
    }

    #[test]
    fn no_duplicate_names_within_a_variant() {
        for v in variants() {
            let mut names: Vec<&str> = v.commands().collect();
            names.sort_unstable();
            let n = names.len();
            names.dedup();
            assert_eq!(names.len(), n, "{} repete um nome", v.id);
        }
    }

    #[test]
    fn every_table_row_cites_a_declaration() {
        for v in variants() {
            for (name, _, decl) in v.table {
                assert!(
                    decl.contains("::"),
                    "{name} em {} sem citação chunk::classe: {decl}",
                    v.id
                );
            }
        }
    }

    #[test]
    fn rongyuan_set_resert_is_one() {
        assert_eq!(opcode("rongyuan-v1", "FEA_CMD_SET_RESERT"), Some(1));
    }

    #[test]
    fn pan1080_set_resert_is_two() {
        assert_eq!(opcode("ms-pan1080", "FEA_CMD_SET_RESERT"), Some(2));
    }

    #[test]
    fn ch585_dongle_resert_is_twenty_six() {
        assert_eq!(opcode("dongle-ch585", "FEA_CMD_SET_RESERT"), Some(26));
    }

    #[test]
    fn kboption_crosses_with_keymatrix() {
        // 9 é SET_KBOPTION numa família e SET_KEYMATRIX na outra.
        assert_eq!(opcode("rongyuan-v1", "FEA_CMD_SET_KBOPTION"), Some(9));
        assert_eq!(opcode("yc500", "FEA_CMD_SET_KBOPTION"), Some(6));
        assert_eq!(opcode("yc500", "FEA_CMD_SET_KEYMATRIX"), Some(9));
    }

    #[test]
    fn unknown_variant_or_name_gives_none() {
        assert_eq!(opcode("nao-existe", "FEA_CMD_SET_RESERT"), None);
        assert_eq!(opcode("rongyuan-v1", "FEA_CMD_NAO_EXISTE"), None);
    }

    #[test]
    fn get_rev_240_belongs_to_one_model_only() {
        assert_eq!(opcode("yc3121-mk825", "FEA_CMD_GET_REV"), Some(240));
        let owners: Vec<&str> = variants()
            .iter()
            .filter(|v| v.opcode("FEA_CMD_GET_REV") == Some(240))
            .map(|v| v.id)
            .collect();
        assert_eq!(owners, vec!["yc3121-mk825"]);
    }

    #[test]
    fn variants_for_command_lists_all_owners() {
        let vs = variants_for_command("FEA_CMD_SET_KBOPTION");
        assert_eq!(vs.len(), 8, "SET_KBOPTION existe em 8 variantes");
    }

    #[test]
    fn variants_for_unknown_command_is_empty() {
        assert!(variants_for_command("FEA_CMD_NAO_EXISTE").is_empty());
    }

    #[test]
    fn opcodes_for_set_resert_has_three_numbers() {
        assert_eq!(opcodes_for_command("FEA_CMD_SET_RESERT"), vec![1, 2, 26]);
    }

    #[test]
    fn resolve_by_variant_slug_is_exact() {
        let r = resolve("ms-pan1080", "FEA_CMD_SET_DEBOUNCE").unwrap();
        assert_eq!(r.opcode, 17);
        assert_eq!(r.confirmed_by, 1);
        assert_eq!(r.variant.id, "ms-pan1080");
    }

    #[test]
    fn resolve_by_family_agrees_when_all_members_agree() {
        let r = resolve("rongyuan-v1", "FEA_CMD_SET_RESERT").unwrap();
        assert_eq!(r.opcode, 1);
        assert_eq!(r.confirmed_by, 3, "três variantes RongYuan concordam");
    }

    #[test]
    fn resolve_refuses_ambiguous_family() {
        match resolve("rongyuan-v1", "FEA_CMD_GET_RF_VERSION") {
            Err(ResolveError::Ambiguous { command, candidates }) => {
                assert_eq!(command, "FEA_CMD_GET_RF_VERSION");
                let mut ops: Vec<u16> = candidates.iter().map(|c| c.opcode).collect();
                ops.sort_unstable();
                ops.dedup();
                assert_eq!(ops, vec![128, 197]);
            }
            other => panic!("esperava Ambiguous, veio {other:?}"),
        }
    }

    #[test]
    fn resolve_unknown_protocol_is_an_error() {
        assert!(matches!(
            resolve("nao-existe", "FEA_CMD_SET_RESERT"),
            Err(ResolveError::UnknownProtocol(_))
        ));
    }

    #[test]
    fn resolve_unknown_command_is_an_error() {
        assert!(matches!(
            resolve("rongyuan-v1", "FEA_CMD_NAO_EXISTE"),
            Err(ResolveError::UnknownCommand { .. })
        ));
    }

    #[test]
    fn twenty_collisions_exist() {
        let c = collisions();
        assert_eq!(c.len(), 20, "nomes com mais de um número");
        for col in c {
            assert!(col.opcodes.len() > 1);
        }
    }

    #[test]
    fn one_hundred_seventeen_command_names() {
        assert_eq!(commands().len(), 117);
    }

    #[test]
    fn collision_for_debounce_is_134_versus_145() {
        let c = collisions()
            .into_iter()
            .find(|c| c.command == "FEA_CMD_GET_DEBOUNCE")
            .expect("GET_DEBOUNCE colide");
        assert_eq!(c.opcodes, vec![134, 145]);
    }
}
