//! Imprime a matriz região × família e os opcodes de cada região.
//!
//! `cargo run -p epomaker-ops --example region-matrix`

use epomaker_ops::{specs_for, FAMILIES};

fn main() {
    println!("{}", epomaker_ops::region_matrix());
    for family in FAMILIES {
        println!("{} ({})", family.name(), family.label());
        for spec in specs_for(family) {
            println!(
                "  {:<17} {:<14} {}",
                spec.kind.name(),
                if spec.is_supported() {
                    format!("{} bytes", spec.len)
                } else {
                    "—".to_string()
                },
                spec.status.label()
            );
            for op in &spec.opcodes {
                println!(
                    "      {:?} {:#04x} {}",
                    op.direction, op.code, op.name
                );
            }
        }
    }
}
