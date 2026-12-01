//! Vector tables de conformidade com o fornecedor para os seis codecs.
//!
//! Cada vetor carrega a proveniência do byte esperado (arquivo:linha do vendor,
//! offset do WASM ou URL do documento) e verifica duas coisas ao mesmo tempo:
//! o encoder reproduz o byte do fornecedor e o decoder devolve o mesmo valor
//! semântico. O relatório [`render_report`] transforma o catálogo em
//! `REPORT.md`; um comando implementado sem vetor aparece como violação
//! ([`FamilyReport::uncovered`]) e quebra o teste, nunca é omitido.
//!
//! Nada aqui abre HID: os vetores são bytes. A suíte inteira roda em
//! milissegundos.

pub mod families;

/// Resultado de um vetor: fio e semântica, com o detalhe da falha.
#[derive(Debug, Clone)]
pub struct VectorResult {
    /// Comando coberto (nome do opcode do vendor).
    pub command: &'static str,
    /// Proveniência do byte esperado.
    pub provenance: Vec<&'static str>,
    /// O encoder produziu exatamente os bytes do fornecedor.
    pub wire_ok: bool,
    /// O decoder devolveu o mesmo valor semântico.
    pub semantic_ok: bool,
    /// Explicação legível do que foi comparado.
    pub detail: String,
}

impl VectorResult {
    /// `true` quando o fio e a semântica batem.
    pub fn passed(&self) -> bool {
        self.wire_ok && self.semantic_ok
    }
}

/// Comando documentado que a crate não implementa, com o motivo.
///
/// A mesma estrutura serve para a lacuna aberta e para a encerrada: na
/// encerrada o motivo diz *por que* o comando não pode ser implementado com a
/// evidência disponível, e o vetor que a acompanha prova a recusa (o codec
/// devolve erro tipado em vez de inventar bytes).
#[derive(Debug, Clone)]
pub struct Gap {
    /// Nome do comando.
    pub command: &'static str,
    /// Por que não há vetor (o que falta e o que fecharia a lacuna).
    pub reason: &'static str,
}

/// Catálogo e resultado de uma família de codec.
#[derive(Debug, Clone)]
pub struct FamilyReport {
    /// Nome da família (crate).
    pub family: &'static str,
    /// Comandos que a crate implementa e que precisam de vetor.
    pub implemented: Vec<&'static str>,
    /// Vetores executados.
    pub vectors: Vec<VectorResult>,
    /// Comandos documentados sem implementação.
    pub gaps: Vec<Gap>,
    /// Comandos encerrados: impossíveis de implementar com a evidência
    /// disponível, cada um com o motivo e (via vetor) a recusa tipada.
    pub closed: Vec<Gap>,
}

impl FamilyReport {
    /// Vetores que falharam.
    pub fn failures(&self) -> Vec<&VectorResult> {
        self.vectors.iter().filter(|v| !v.passed()).collect()
    }

    /// Comandos implementados que ficaram sem nenhum vetor.
    pub fn uncovered(&self) -> Vec<&'static str> {
        self.implemented
            .iter()
            .copied()
            .filter(|cmd| !self.vectors.iter().any(|v| v.command == *cmd))
            .collect()
    }

    /// Lacunas abertas + encerradas, o número que o relatório declara.
    pub fn declared_gaps(&self) -> usize {
        self.gaps.len() + self.closed.len()
    }

    /// Fontes de proveniência distintas usadas pela família.
    pub fn sources(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self
            .vectors
            .iter()
            .flat_map(|v| v.provenance.iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Acumulador usado por cada módulo de família.
pub struct Harness {
    report: FamilyReport,
}

impl Harness {
    /// Começa uma família com a lista de comandos implementados.
    pub fn new(family: &'static str, implemented: &[&'static str]) -> Self {
        Harness {
            report: FamilyReport {
                family,
                implemented: implemented.to_vec(),
                vectors: Vec::new(),
                gaps: Vec::new(),
                closed: Vec::new(),
            },
        }
    }

    /// Registra um vetor já avaliado.
    pub fn record(
        &mut self,
        command: &'static str,
        provenance: &[&'static str],
        wire_ok: bool,
        semantic_ok: bool,
        detail: impl Into<String>,
    ) {
        self.report.vectors.push(VectorResult {
            command,
            provenance: provenance.to_vec(),
            wire_ok,
            semantic_ok,
            detail: detail.into(),
        });
    }

    /// Compara o fio byte a byte e a semântica de uma vez.
    ///
    /// `expected` é comparado com o prefixo de `actual`; o resto precisa ser
    /// zero, porque todo pacote é um relatório de tamanho fixo.
    pub fn exact(
        &mut self,
        command: &'static str,
        provenance: &[&'static str],
        expected: &[u8],
        actual: &[u8],
        semantic_ok: bool,
        semantic_detail: &str,
    ) {
        let wire_ok = actual.len() >= expected.len()
            && actual[..expected.len()] == *expected
            && actual[expected.len()..].iter().all(|b| *b == 0);
        let detail = if wire_ok {
            format!("{semantic_detail}: fio e semântica batem")
        } else {
            format!(
                "{semantic_detail}: fio divergiu; esperado {:02X?}, obtido {:02X?}",
                expected,
                &actual[..actual.len().min(expected.len())]
            )
        };
        self.record(command, provenance, wire_ok, semantic_ok, detail);
    }

    /// Registra um comando documentado sem implementação.
    pub fn gap(&mut self, command: &'static str, reason: &'static str) {
        self.report.gaps.push(Gap { command, reason });
    }

    /// Registra um comando encerrado: documentado, mas impossível de
    /// implementar com a evidência disponível.
    ///
    /// O chamador deve registrar também o vetor que prova a recusa, para que a
    /// lacuna encerrada nunca seja uma afirmação sem teste.
    pub fn closed(&mut self, command: &'static str, reason: &'static str) {
        self.report.closed.push(Gap { command, reason });
    }

    /// Fecha a família.
    pub fn finish(self) -> FamilyReport {
        self.report
    }
}

/// Roda todas as famílias.
pub fn run_all() -> Vec<FamilyReport> {
    vec![
        families::royuan::run(),
        families::via::run(),
        families::sonix::run(),
        families::ruilianwei::run(),
        families::ch585::run(),
        families::oemsdk::run(),
    ]
}

/// `true` quando toda família está sem falha e sem comando descoberto.
pub fn all_green(reports: &[FamilyReport]) -> bool {
    reports
        .iter()
        .all(|r| r.failures().is_empty() && r.uncovered().is_empty())
}

/// Gera o `REPORT.md` em PT-BR a partir do catálogo executado.
pub fn render_report(reports: &[FamilyReport]) -> String {
    let mut out = String::new();
    out.push_str("# Conformidade com o fornecedor — vetores por codec\n\n");
    out.push_str(
        "Relatório gerado por `crates/conformance-vectors` a partir do mesmo catálogo que a suíte \
         executa. Cada vetor afirma duas coisas: o encoder reproduz o byte do fornecedor e o \
         decoder devolve o mesmo valor semântico. A coluna **lacunas** conta dois tipos, nenhum \
         deles pulado em silêncio: as **abertas** (o código documenta e ainda não implementa) e as \
         **encerradas** (impossíveis com a evidência disponível: cada uma tem o motivo e um vetor \
         que prova a recusa tipada, listados no fim de cada família).\n\n",
    );
    out.push_str(
        "| família | comandos implementados | vetores | proveniência | lacunas |\n\
         |---|---|---|---|---|\n",
    );
    for report in reports {
        let mut names = report.implemented.join(", ");
        if names.len() > 140 {
            names.truncate(137);
            names.push_str("…");
        }
        let mut sources = report.sources();
        if sources.len() > 3 {
            sources.truncate(3);
            sources.push("…");
        }
        let gap_count = report.gaps.len();
        let closed = report.closed.len();
        let gap_cell = if closed == 0 {
            format!("{gap_count}")
        } else {
            format!(
                "{gap_count} ({closed} encerrada{})",
                if closed == 1 { "" } else { "s" }
            )
        };
        out.push_str(&format!(
            "| `{}` | {} — {} | {} | {} | {} |\n",
            report.family,
            report.implemented.len(),
            names,
            report.vectors.len(),
            sources.join("; "),
            gap_cell
        ));
    }

    out.push_str("\n## Vetores por família\n\n");
    for report in reports {
        // O placar (`tools/ruler.py`) lê esta linha: três números, nesta ordem.
        // A terceira coluna é o que o próprio catálogo chama de lacuna
        // declarada — abertas + encerradas —, senão um comando documentado e
        // impossível de implementar sumiria do denominador.
        out.push_str(&format!(
            "### `{}`\n\n{} vetores, {} comandos implementados, {} lacunas declaradas.\n\n",
            report.family,
            report.vectors.len(),
            report.implemented.len(),
            report.declared_gaps()
        ));
        out.push_str("| comando | fio | semântica | proveniência |\n|---|---|---|---|\n");
        for vector in &report.vectors {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} |\n",
                vector.command,
                if vector.wire_ok { "ok" } else { "FALHOU" },
                if vector.semantic_ok { "ok" } else { "FALHOU" },
                vector.provenance.join("; ")
            ));
        }
        out.push('\n');
        if !report.gaps.is_empty() {
            out.push_str("Lacunas abertas:\n\n");
            out.push_str("| comando | motivo / o que fecharia |\n|---|---|\n");
            for gap in &report.gaps {
                out.push_str(&format!("| `{}` | {} |\n", gap.command, gap.reason));
            }
            out.push('\n');
        }
        if !report.closed.is_empty() {
            out.push_str("Lacunas encerradas — impossíveis com a evidência disponível:\n\n");
            out.push_str("| comando | por que não dá para implementar |\n|---|---|\n");
            for gap in &report.closed {
                out.push_str(&format!("| `{}` | {} |\n", gap.command, gap.reason));
            }
            out.push('\n');
        }
    }
    out
}
