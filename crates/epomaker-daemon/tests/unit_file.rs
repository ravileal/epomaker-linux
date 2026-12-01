//! A unidade systemd é um arquivo da crate, não um bloco de README.
//!
//! Nada é instalado por teste: só se lê o arquivo que o usuário vai copiar e se
//! confere que ele carrega as decisões do serviço — socket em runtime dir,
//! nenhuma família de endereço além de `AF_UNIX`, sem privilégios e sem
//! escrita fora do diretório de backups — e que o README aponta para ele.

use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn unit() -> String {
    let path = manifest_dir().join("units/epomakerd.service");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn the_unit_file_ships_inside_the_crate() {
    let path = manifest_dir().join("units/epomakerd.service");
    assert!(path.is_file(), "{} precisa existir", path.display());
}

#[test]
fn the_unit_runs_the_daemon_on_the_runtime_socket() {
    let text = unit();
    assert!(text.contains("[Unit]"), "{text}");
    assert!(text.contains("[Service]"), "{text}");
    assert!(text.contains("[Install]"), "{text}");
    assert!(
        text.contains("ExecStart=/usr/local/bin/epomakerd --socket %t/epomaker/epomakerd.sock"),
        "{text}"
    );
    assert!(text.contains("RuntimeDirectory=epomaker"), "{text}");
    assert!(text.contains("RuntimeDirectoryMode=0700"), "{text}");
    assert!(text.contains("Restart=on-failure"), "{text}");
    assert!(text.contains("WantedBy=default.target"), "{text}");
}

#[test]
fn the_unit_keeps_the_no_network_and_no_privilege_posture() {
    let text = unit();
    assert!(text.contains("RestrictAddressFamilies=AF_UNIX"), "{text}");
    assert!(!text.contains("AF_INET"), "nenhuma família de rede: {text}");
    assert!(
        !text.contains("AF_INET6"),
        "nenhuma família de rede: {text}"
    );
    assert!(text.contains("NoNewPrivileges=yes"), "{text}");
    assert!(text.contains("ProtectSystem=strict"), "{text}");
    assert!(text.contains("ProtectHome=read-only"), "{text}");
    assert!(
        text.contains("ReadWritePaths=%h/.local/share/epomaker"),
        "{text}"
    );
    assert!(text.contains("SystemCallFilter=@system-service"), "{text}");
}

#[test]
fn the_readme_points_at_the_file_instead_of_inlining_it() {
    let readme = std::fs::read_to_string(manifest_dir().join("README.md")).expect("README");
    assert!(readme.contains("units/epomakerd.service"), "{readme}");
    assert!(
        !readme.contains("[Service]"),
        "a unidade deixou de ser um bloco solto no README"
    );
    // Instruções de instalação com prévia antes de copiar/habilitar.
    assert!(readme.contains("systemd-analyze verify"), "{readme}");
    assert!(
        readme.contains("install -Dvn644"),
        "prévia antes da cópia: {readme}"
    );
    assert!(
        readme.contains("systemctl --user daemon-reload"),
        "{readme}"
    );
    // E o consumidor do fluxo de eventos.
    assert!(readme.contains("epomaker watch"), "{readme}");
}
