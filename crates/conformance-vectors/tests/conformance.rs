//! A suíte: cada família precisa ficar verde, todo comando implementado precisa
//! de vetor e o `REPORT.md` é gerado do mesmo catálogo.

use std::path::Path;

use conformance_vectors::{all_green, render_report, run_all};

#[test]
fn every_vector_passes_and_every_implemented_command_is_covered() {
    let reports = run_all();
    let mut failures = Vec::new();
    let mut missing = Vec::new();
    for report in &reports {
        for failure in report.failures() {
            failures.push(format!(
                "[{}] {}: {} (proveniência: {})",
                report.family,
                failure.command,
                failure.detail,
                failure.provenance.join("; ")
            ));
        }
        for command in report.uncovered() {
            missing.push(format!("[{}] sem vetor: {command}", report.family));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    assert!(missing.is_empty(), "\n{}", missing.join("\n"));
    assert!(all_green(&reports));

    // Catálogo não pode ficar vazio nem perder uma família.
    assert_eq!(
        reports.len(),
        6,
        "seis famílias: royuan, via, sonix, ruilianwei, ch585, oemsdk"
    );
    for report in &reports {
        assert!(
            !report.vectors.is_empty(),
            "[{}] tem vetores",
            report.family
        );
    }
}

#[test]
fn report_md_is_generated_from_the_catalog() {
    let reports = run_all();
    let markdown = render_report(&reports);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("REPORT.md");
    std::fs::write(&path, &markdown).expect("escreve REPORT.md");

    assert!(markdown
        .contains("| família | comandos implementados | vetores | proveniência | lacunas |"));
    for report in &reports {
        assert!(markdown.contains(&format!("`{}`", report.family)));
    }
    // O arquivo em disco é o que o teste acabou de gerar.
    let on_disk = std::fs::read_to_string(&path).expect("lê REPORT.md");
    assert_eq!(on_disk, markdown);
}

#[test]
fn totals_are_reported_per_family() {
    let reports = run_all();
    let total: usize = reports.iter().map(|r| r.vectors.len()).sum();
    assert!(total >= 100, "esperava uma tabela densa, veio {total}");
    for report in &reports {
        eprintln!(
            "{:<20} {:>3} vetores  {:>2} implementados  {:>2} lacunas",
            report.family,
            report.vectors.len(),
            report.implemented.len(),
            report.gaps.len()
        );
    }
}
