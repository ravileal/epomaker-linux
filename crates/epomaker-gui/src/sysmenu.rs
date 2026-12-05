//! O menu "Mais" e o que esta pilha consegue (e não consegue) fazer com a
//! sessão do desktop.
//!
//! O menu reúne o que estava espalhado pelas abas — salvar o esquema completo,
//! importar/exportar, a descoberta HID, o Sobre e sair — sem mexer na sidebar,
//! que continua sendo o mapa das telas.
//!
//! Três recursos do sistema cabem em egui/eframe e no SO, sem crate nova:
//!
//! * minimizar ao fechar: `ViewportCommand::Minimized` mais `CancelClose` na
//!   mesma requisição de fechamento;
//! * iniciar com a sessão: um arquivo XDG em `~/.config/autostart/`, escrito e
//!   removido por este módulo (nada além de um `.desktop` textual);
//! * notificações: `notify-send` do desktop, pelo mesmo padrão de sondar e
//!   disparar que o som de clique usa. Se o binário não existe, o switch fica
//!   desligado e a tela diz o motivo.
//!
//! Bandeja não cabe: o eframe 0.31 não tem StatusNotifier/AppIndicator e uma
//! bandeja exigiria uma crate nova (`ksni`/`tray-icon`). Em vez de um botão que
//! não faz nada, o menu declara a ausência com o motivo.
//!
//! Nada aqui abre HID, lê página ou grava na placa: o pior efeito possível é
//! um `.desktop` no diretório do usuário e um `notify-send` disparado.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::prelude::*;

/// Bandeja do sistema: ausente por decisão, com o motivo que a tela mostra.
pub const TRAY_ABSENT: &str = "bandeja do sistema · ausente: o eframe 0.31 não expõe \
    StatusNotifier/AppIndicator e uma bandeja exigiria crate nova (ksni/tray-icon); \
    abrir a janela pelo ícone fica sem esse atalho, e o app não finge um ícone que não existe";

/// Editor de estados do preview: ausente porque não há dado por estado.
pub const PREVIEW_STATES_ABSENT: &str = "editor de estados do preview (default/hover/current/\
    current_hover) · ausente: o componente do fornecedor empilha cópias do mesmo desenho e o \
    extrator lê só o primeiro estado (`layout_builtin.rs`, regra 1); não existe keycode nem \
    opcode por estado, então o editor não teria o que gravar";

/// Reset de fábrica do mapa/iluminação: recusado, não escondido.
pub const FACTORY_RESET_REFUSED: &str = "reset de fábrica do mapa/iluminação · recusado: não \
    existe blob de padrões de fábrica para layouts e camadas arbitrários — o próprio app do \
    fornecedor responde `noDefaultKeycodeForLayer` (\"sem código de fábrica para esta camada\") \
    e só oferece \"resetar tudo\"; refazer o mapa e a iluminação inteiros seria uma escrita de \
    região que esta GUI nunca provou, e uma interrupção no meio deixaria a camada pela metade, \
    sem leitura por tecla que a recupere";

/// O caminho seguro que a recusa oferece no lugar.
pub const SAFE_RESET_PATH: &str = "o caminho seguro é por tecla e por preset: Restore Key \
    (keycode do fornecedor, no formulário avançado) devolve uma tecla ao padrão com releitura \
    comparada, e os presets/esquemas nomeados reaplicam valores lidos, um frame por campo";

/// A recusa do reset de fábrica com o portão de diagnóstico aplicado.
///
/// Ligado, o texto medido volta inteiro (inclusive o nome que o app do
/// fornecedor devolve). Desligado, a recusa continua dita por inteiro sem
/// citar API do fornecedor.
pub fn factory_reset_refused(debug: bool) -> &'static str {
    if debug {
        return FACTORY_RESET_REFUSED;
    }
    "reset de fábrica do mapa/iluminação · recusado: não existe conjunto de padrões \
     de fábrica para layouts e camadas inteiras — o app do fornecedor só oferece \
     \"resetar tudo\"; refazer o mapa e a iluminação inteiros seria uma escrita de \
     região que esta janela nunca provou, e uma interrupção no meio deixaria a camada \
     pela metade, sem leitura por tecla que a recupere"
}

/// O caminho seguro da recusa, com o mesmo portão.
pub fn safe_reset_path(debug: bool) -> &'static str {
    if debug {
        return SAFE_RESET_PATH;
    }
    "o caminho seguro é por tecla e por preset: \"Restaurar tecla\" no formulário \
     avançado devolve uma tecla ao padrão com releitura comparada, e os presets e \
     esquemas nomeados reaplicam valores lidos, um valor por vez"
}

/// Nome do arquivo XDG que liga o app na sessão.
pub const AUTOSTART_FILE: &str = "epomaker-gui.desktop";

/// O que o pedido de fechar deve fazer, já decidido sem tocar no viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAction {
    /// Há rascunho: o diálogo de saída responde primeiro.
    AskDraft,
    /// Sem rascunho e "minimizar ao fechar" ligado: some para a barra de tarefas.
    Minimize,
    /// Fecha de verdade (saída explícita ou switch desligado).
    Close,
}

/// Pedidos que o menu devolve para o shell aplicar depois do quadro. O menu
/// não muta a aba nem abre painel enquanto desenha: ele só sinaliza.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuSignals {
    pub global_save: bool,
    pub import_export: bool,
    pub discovery: bool,
    pub about: bool,
    pub quit: bool,
    pub factory_reset: bool,
    /// Rota do fornecedor 指针设置: abre a aba Mouse no bloco do ponteiro.
    pub mouse_pointer: bool,
    /// Rota do fornecedor 性能设置: abre a aba Mouse no painel de desempenho.
    pub mouse_performance: bool,
}

/// As preferências de sistema, persistidas no mesmo `prefs.json` do som de
/// clique (uma chave por switch, sem sobrescrever as outras).
pub struct SystemMenu {
    pub minimize_on_close: bool,
    pub autostart: bool,
    pub notifications: bool,
    /// Caminho do `prefs.json`.
    pub path: PathBuf,
    /// O `.desktop` do autostart, quando o diretório do usuário resolve.
    pub autostart_path: Option<PathBuf>,
    /// `notify-send` encontrado no PATH.
    pub notify_bin: Option<PathBuf>,
    /// Por que a última gravação falhou; a tela mostra em vez de perder a escolha.
    pub save_error: Option<String>,
    /// O resultado do último gesto de sistema, para a linha do menu.
    pub last: Option<(bool, String)>,
}

/// `$XDG_CONFIG_HOME/epomaker-gui/prefs.json`, else `~/.config/…` — o mesmo do
/// som de clique, para que exista um arquivo só.
pub fn prefs_path() -> PathBuf {
    crate::clicksound::prefs_path()
}

/// `$XDG_CONFIG_HOME/autostart`, else `~/.config/autostart`. `None` quando nem
/// XDG_CONFIG_HOME nem HOME existem: sem diretório, nada é gravado.
pub fn autostart_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("autostart"))
}

/// O `.desktop` que liga o app na sessão.
pub fn autostart_path() -> Option<PathBuf> {
    autostart_dir().map(|dir| dir.join(AUTOSTART_FILE))
}

/// Merge de uma chave booleana no `prefs.json`: lê o objeto existente, troca
/// só a chave pedida e grava. Um arquivo ilegível vira objeto novo — nunca se
/// apaga o que já estava lá por causa de uma chave só.
pub fn update_prefs(path: &Path, key: &str, value: bool) -> Result<(), String> {
    let mut prefs = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    prefs.insert(key.to_string(), serde_json::Value::Bool(value));
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("não consigo criar {}: {error}", parent.display()))?;
        }
    }
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(prefs))
        .map_err(|error| error.to_string())?;
    std::fs::write(path, text)
        .map_err(|error| format!("não consigo gravar {}: {error}", path.display()))
}

/// O valor de um `Exec=` do `.desktop`: o caminho entre aspas, com os escapes
/// que a especificação exige dentro de aspas.
pub fn exec_value(exec: &Path) -> String {
    let raw = exec.display().to_string();
    let escaped = raw
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$");
    format!("\"{escaped}\"")
}

/// O arquivo de autostart inteiro. Sem `Hidden`, sem terminal, sem HID: só
/// abre a mesma janela que o menu do usuário abriria.
pub fn autostart_entry(exec: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=EPOMAKER — configuração\n\
         Comment=Configurador desktop para as placas EPOMAKER\n\
         Exec={}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        exec_value(exec)
    )
}

/// Grava o `.desktop` (criando o diretório). `create_new` não é necessário: o
/// arquivo é nosso, com nome fixo, e reescrevê-lo é idempotente.
pub fn write_autostart(path: &Path, exec: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("não consigo criar {}: {error}", parent.display()))?;
    }
    std::fs::write(path, autostart_entry(exec))
        .map_err(|error| format!("não consigo gravar {}: {error}", path.display()))
}

/// Remove o arquivo. Ausente já é o estado desejado.
pub fn remove_autostart(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("não consigo remover {}: {error}", path.display())),
    }
}

/// `notify-send` no PATH, se existir.
pub fn probe_notifier(dirs: &[PathBuf]) -> Option<PathBuf> {
    crate::clicksound::find_in(dirs, "notify-send")
}

/// Por que não há notificação, na frase que a tela mostra.
pub const NOTIFY_ABSENT: &str = "notificações · ausentes: `notify-send` não está no PATH; o \
    aviso continua só na linha de status da janela, e o switch não liga";

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default()
}

impl SystemMenu {
    /// Estado real da máquina: prefere carregar do `prefs.json` e sonda o PATH.
    pub fn load() -> Self {
        Self::load_at(&prefs_path(), autostart_path().as_deref(), &path_dirs())
    }

    /// O carregamento com tudo injetado, para teste e para a janela real.
    pub fn load_at(prefs: &Path, autostart: Option<&Path>, dirs: &[PathBuf]) -> Self {
        let stored = std::fs::read_to_string(prefs)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        let flag = |key: &str| {
            stored
                .as_ref()
                .and_then(|value| value.get(key))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        Self {
            minimize_on_close: flag("minimize_on_close"),
            autostart: autostart.map(Path::exists).unwrap_or(false),
            notifications: flag("notifications"),
            path: prefs.to_path_buf(),
            autostart_path: autostart.map(Path::to_path_buf),
            notify_bin: probe_notifier(dirs),
            save_error: None,
            last: None,
        }
    }

    /// Uma janela sem persistência e sem sondagem, para os testes do app: um
    /// teste nunca deve gravar em `$HOME` nem disparar `notify-send`.
    pub fn inert() -> Self {
        Self {
            minimize_on_close: false,
            autostart: false,
            notifications: false,
            path: PathBuf::new(),
            autostart_path: None,
            notify_bin: None,
            save_error: None,
            last: None,
        }
    }

    /// Grava uma chave; um caminho vazio (janela de teste) só atualiza a
    /// memória. O erro fica em `save_error` e é devolvido.
    fn save(&mut self, key: &str, value: bool) -> Result<(), String> {
        if self.path.as_os_str().is_empty() {
            self.save_error = None;
            return Ok(());
        }
        let result = update_prefs(&self.path, key, value);
        self.save_error = result.as_ref().err().cloned();
        result
    }

    pub fn set_minimize_on_close(&mut self, value: bool) -> Result<(), String> {
        self.minimize_on_close = value;
        self.save("minimize_on_close", value)
    }

    /// Notificação só liga se houver `notify-send`; ligar sem ele seria um
    /// switch que promete um aviso que nunca sai.
    pub fn set_notifications(&mut self, value: bool) -> Result<(), String> {
        if value && self.notify_bin.is_none() {
            self.notifications = false;
            let reason = NOTIFY_ABSENT.to_string();
            self.last = Some((false, reason.clone()));
            return Err(reason);
        }
        self.notifications = value;
        self.save("notifications", value)
    }

    /// Escreve ou remove o `.desktop`. `current_exe` não existe em teste, então
    /// a execução é sempre explícita aqui.
    pub fn set_autostart_from(&mut self, enabled: bool, exec: &Path) -> Result<(), String> {
        let Some(path) = self.autostart_path.clone() else {
            self.autostart = false;
            let reason = "sem XDG_CONFIG_HOME nem HOME: não há diretório de autostart para \
                          escrever"
                .to_string();
            self.last = Some((false, reason.clone()));
            return Err(reason);
        };
        let result = if enabled {
            write_autostart(&path, exec)
        } else {
            remove_autostart(&path)
        };
        match result {
            Ok(()) => {
                self.autostart = enabled;
                self.last = Some((
                    true,
                    if enabled {
                        format!("inicia com a sessão: {}", path.display())
                    } else {
                        "autostart removido; a sessão não abre mais a janela sozinha".to_string()
                    },
                ));
                Ok(())
            }
            Err(error) => {
                self.autostart = path.exists();
                self.last = Some((false, error.clone()));
                Err(error)
            }
        }
    }

    /// O caminho real, com o binário desta execução.
    pub fn set_autostart(&mut self, enabled: bool) -> Result<(), String> {
        let exec = std::env::current_exe()
            .map_err(|error| format!("não sei o caminho do próprio executável: {error}"));
        match exec {
            Ok(exec) => self.set_autostart_from(enabled, &exec),
            Err(error) => {
                self.last = Some((false, error.clone()));
                Err(error)
            }
        }
    }

    pub fn notifications_available(&self) -> bool {
        self.notify_bin.is_some()
    }

    /// Dispara um aviso do desktop. O processo é colhido fora da thread da UI;
    /// nada espera por ele. `false` quando o switch está desligado ou não há
    /// `notify-send`.
    pub fn notify(&self, title: &str, body: &str) -> bool {
        if !self.notifications {
            return false;
        }
        let Some(bin) = self.notify_bin.clone() else {
            return false;
        };
        let mut command = Command::new(bin);
        command
            .args(["--app-name=epomaker-gui", title, body])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                true
            }
            Err(_) => false,
        }
    }

    /// A decisão do pedido de fechar, pura: rascunho sempre pergunta, saída
    /// explícita sempre fecha, e só o fechamento comum minimiza.
    pub fn close_action(&self, has_draft: bool, exit_confirmed: bool) -> CloseAction {
        if exit_confirmed {
            CloseAction::Close
        } else if has_draft {
            CloseAction::AskDraft
        } else if self.minimize_on_close {
            CloseAction::Minimize
        } else {
            CloseAction::Close
        }
    }
}

/// Desenha o menu "Mais" numa barra no topo, sem tocar na sidebar. Devolve os
/// pedidos que o shell aplica; os switches já são aplicados aqui porque a
/// gravação é local e o resultado aparece na própria linha do menu.
pub(crate) fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    system: &mut SystemMenu,
    debug: &mut bool,
) -> MenuSignals {
    let p = theme.palette;
    let mut signals = MenuSignals::default();
    let button = ui.menu_button("Mais  ", |ui| {
        ui.set_min_width(300.0);
        ui.label(
            RichText::new("as ações que ficavam espalhadas pelas abas")
                .size(theme.type_scale.micro)
                .color(p.text_muted),
        );
        ui.separator();
        // The one switch for the diagnostic layer: off is the product, on is
        // the protocol view. The value lives in memory for the session.
        ui.checkbox(debug, "Diagnóstico")
            .on_hover_text("mostra opcodes, frames em hex, orçamentos e as notas de captura");
        ui.separator();
        if ui
            .button("Salvar esquema completo…")
            .on_hover_text(
                "abre Configurações locais no cartão que grava as seis áreas num esquema nomeado",
            )
            .clicked()
        {
            signals.global_save = true;
        }
        if ui
            .button("Importar / exportar…")
            .on_hover_text("abre Configurações locais: arquivos .json e .epbak do seu disco")
            .clicked()
        {
            signals.import_export = true;
        }
        ui.separator();
        ui.menu_button("Mouse", |ui| {
            ui.set_min_width(320.0);
            ui.label(
                RichText::new("as duas rotas do fornecedor caem na mesma aba Mouse")
                    .size(theme.type_scale.micro)
                    .color(p.text_muted),
            );
            if ui
                .button("Ponteiro…")
                .on_hover_text("abre a aba Mouse e aponta o bloco DPI/polling/LOD")
                .clicked()
            {
                signals.mouse_pointer = true;
                ui.close_menu();
            }
            if ui
                .button("Desempenho…")
                .on_hover_text("abre a aba Mouse e aponta o Painel de desempenho")
                .clicked()
            {
                signals.mouse_performance = true;
                ui.close_menu();
            }
        });
        if ui
            .button("Descoberta HID…")
            .on_hover_text("enumera os aparelhos; não abre transporte nem lê página")
            .clicked()
        {
            signals.discovery = true;
        }
        if ui.button("Sobre").clicked() {
            signals.about = true;
        }
        ui.separator();
        ui.menu_button("Sistema", |ui| {
            ui.set_min_width(360.0);
            let mut minimize = system.minimize_on_close;
            if ui
                .checkbox(&mut minimize, "minimizar ao fechar")
                .on_hover_text("o X esconde a janela em vez de encerrar; Sair fecha de verdade")
                .changed()
            {
                let _ = system.set_minimize_on_close(minimize);
            }
            let mut autostart = system.autostart;
            if ui
                .checkbox(&mut autostart, "iniciar com a sessão")
                .on_hover_text(match &system.autostart_path {
                    Some(path) => format!("escreve {}", path.display()),
                    None => "sem XDG_CONFIG_HOME nem HOME".to_string(),
                })
                .changed()
            {
                let _ = system.set_autostart(autostart);
            }
            let notify_ready = system.notifications_available();
            let mut notifications = system.notifications;
            let response = ui.add_enabled(
                notify_ready,
                egui::Checkbox::new(&mut notifications, "notificações do desktop"),
            );
            if response.changed() {
                let _ = system.set_notifications(notifications);
            }
            if !notify_ready {
                response.on_disabled_hover_text(NOTIFY_ABSENT);
                ui.label(
                    RichText::new(NOTIFY_ABSENT)
                        .size(theme.type_scale.micro)
                        .color(p.warn),
                );
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(TRAY_ABSENT)
                    .size(theme.type_scale.micro)
                    .color(p.warn),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(PREVIEW_STATES_ABSENT)
                    .size(theme.type_scale.micro)
                    .color(p.warn),
            );
            ui.add_space(6.0);
            if ui
                .button("Reset de fábrica do mapa/iluminação…")
                .on_hover_text("recusado: mostra o motivo e o caminho seguro, sem gravar nada")
                .clicked()
            {
                signals.factory_reset = true;
            }
            if let Some((ok, text)) = &system.last {
                ui.label(
                    RichText::new(text)
                        .size(theme.type_scale.micro)
                        .color(if *ok { p.text_muted } else { p.danger }),
                );
            }
            if let Some(error) = &system.save_error {
                ui.label(
                    RichText::new(format!("o switch não foi salvo: {error}"))
                        .size(theme.type_scale.micro)
                        .color(p.danger),
                );
            }
        });
        ui.separator();
        if ui.button("Sair").clicked() {
            signals.quit = true;
        }
    });
    // A caret, not a second tab: the glyph box that "▾" produced in the
    // shipped face looked like a missing character, so it is drawn.
    let caret = egui::pos2(
        button.response.rect.right() - 9.0,
        button.response.rect.center().y,
    );
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            caret + egui::vec2(-4.0, -2.0),
            caret + egui::vec2(4.0, -2.0),
            caret + egui::vec2(0.0, 3.0),
        ],
        p.text_muted,
        egui::Stroke::NONE,
    ));
    signals
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("epomaker-gui-sysmenu-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn fake_bin(dir: &Path, name: &str) {
        let path = dir.join(name);
        fs::write(&path, b"#!/bin/sh\nexit 0\n").expect("binario falso");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&path).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&path, perms).expect("chmod");
        }
    }

    /// Gravar um switch não pode apagar os outros: o `prefs.json` é um só.
    #[test]
    fn saving_one_switch_keeps_the_others_in_the_same_file() {
        let dir = scratch("merge");
        let prefs = dir.join("epomaker-gui").join("prefs.json");
        update_prefs(&prefs, "click_sound", true).expect("primeira chave");
        update_prefs(&prefs, "minimize_on_close", true).expect("segunda chave");
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&prefs).expect("arquivo")).expect("json");
        assert_eq!(
            parsed.get("click_sound").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            parsed.get("minimize_on_close").and_then(|v| v.as_bool()),
            Some(true)
        );
        // A leitura da máquina vê as duas chaves.
        let loaded = SystemMenu::load_at(&prefs, None, &[]);
        assert!(loaded.minimize_on_close);
        assert!(!loaded.notifications);
        let _ = fs::remove_dir_all(dir);
    }

    /// O autostart é um `.desktop` nosso, escrito e removido pelo próprio app.
    #[test]
    fn autostart_writes_and_removes_only_our_desktop_file() {
        let dir = scratch("autostart");
        let file = dir.join("autostart").join(AUTOSTART_FILE);
        let exec = PathBuf::from("/usr/local/bin/epomaker-gui");
        write_autostart(&file, &exec).expect("grava");
        let text = fs::read_to_string(&file).expect("arquivo");
        assert!(text.contains("Type=Application"));
        assert!(text.contains("Exec=\"/usr/local/bin/epomaker-gui\""));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
        assert!(!text.contains("Terminal=true"));
        let loaded = SystemMenu::load_at(&dir.join("prefs.json"), Some(&file), &[]);
        assert!(loaded.autostart, "o arquivo presente é o estado ligado");
        remove_autostart(&file).expect("remove");
        assert!(!file.exists());
        // Remover de novo não é erro: ausente já é o estado desejado.
        remove_autostart(&file).expect("remover duas vezes");
        let _ = fs::remove_dir_all(dir);
    }

    /// Um caminho com espaço e símbolo de shell continua sendo um `Exec=` de
    /// um argumento só.
    #[test]
    fn exec_with_spaces_and_shell_symbols_is_quoted() {
        let value = exec_value(Path::new("/opt/minha pasta/$app/gui"));
        assert_eq!(value, "\"/opt/minha pasta/\\$app/gui\"");
        let entry = autostart_entry(Path::new("/opt/gui"));
        assert!(entry.contains("Exec=\"/opt/gui\""));
    }

    /// Sem `notify-send` o switch não liga e diz por quê; com ele, liga.
    #[test]
    fn notifications_require_the_desktop_binary() {
        let dir = scratch("notify");
        let prefs = dir.join("prefs.json");
        let mut menu = SystemMenu::load_at(&prefs, None, &[dir.clone()]);
        assert!(!menu.notifications_available());
        let error = menu.set_notifications(true).expect_err("sem binário");
        assert!(error.contains("notify-send"));
        assert!(!menu.notifications, "o switch não fica ligado mentindo");

        fake_bin(&dir, "notify-send");
        let mut menu = SystemMenu::load_at(&prefs, None, &[dir.clone()]);
        assert!(menu.notifications_available());
        menu.set_notifications(true).expect("liga");
        assert!(menu.notifications);
        let reloaded = SystemMenu::load_at(&prefs, None, &[dir.clone()]);
        assert!(reloaded.notifications, "a escolha persiste");
        let _ = fs::remove_dir_all(dir);
    }

    /// O pedido de fechar: rascunho pergunta; saída explícita fecha; só o
    /// fechamento comum minimiza.
    #[test]
    fn closing_asks_for_a_draft_and_minimizes_only_on_request() {
        let mut menu = SystemMenu::inert();
        assert_eq!(menu.close_action(false, false), CloseAction::Close);
        assert_eq!(menu.close_action(true, false), CloseAction::AskDraft);
        menu.minimize_on_close = true;
        assert_eq!(menu.close_action(false, false), CloseAction::Minimize);
        assert_eq!(menu.close_action(true, false), CloseAction::AskDraft);
        assert_eq!(menu.close_action(false, true), CloseAction::Close);
        assert_eq!(menu.close_action(true, true), CloseAction::Close);
    }

    /// Um diretório sem escrita devolve erro e não deixa o switch ligado.
    #[test]
    fn a_failed_autostart_write_is_reported_and_not_claimed() {
        let dir = scratch("autostart-fail");
        let bad = PathBuf::from("/proc/sem-escrita/autostart").join(AUTOSTART_FILE);
        let mut menu = SystemMenu::load_at(&dir.join("prefs.json"), Some(&bad), &[]);
        let error = menu
            .set_autostart_from(true, Path::new("/usr/bin/true"))
            .expect_err("sem escrita");
        assert!(error.contains("não consigo"));
        assert!(!menu.autostart);
        assert!(menu.last.as_ref().map(|(ok, _)| !ok).unwrap_or(false));
        let _ = fs::remove_dir_all(dir);
    }

    /// Sem HOME/XDG não há onde escrever: a recusa é a resposta, não um pânico.
    #[test]
    fn no_config_directory_refuses_autostart_with_a_reason() {
        let mut menu = SystemMenu::inert();
        menu.autostart_path = None;
        let error = menu
            .set_autostart_from(true, Path::new("/usr/bin/true"))
            .expect_err("sem diretório");
        assert!(error.contains("XDG_CONFIG_HOME"));
        assert!(!menu.autostart);
    }

    /// O som de clique e o menu dividem o mesmo `prefs.json`: gravar um não
    /// pode esquecer o outro.
    #[test]
    fn the_click_switch_and_the_system_menu_share_one_file() {
        let dir = scratch("shared");
        let prefs = dir.join("prefs.json");
        let mut menu = SystemMenu::load_at(&prefs, None, &[]);
        menu.set_minimize_on_close(true).expect("grava minimizar");

        let mut sound = crate::clicksound::ClickSound::load_from(&prefs);
        sound.set_enabled(true).expect("grava som");

        let reloaded = SystemMenu::load_at(&prefs, None, &[]);
        assert!(
            reloaded.minimize_on_close,
            "ligar o som não apaga o switch do sistema"
        );
        let sound = crate::clicksound::ClickSound::load_from(&prefs);
        assert!(sound.enabled, "ligar o switch do sistema não apaga o som");
        let _ = fs::remove_dir_all(dir);
    }

    /// O aviso só sai com o switch ligado e um binário de verdade; desligado,
    /// não há processo nenhum.
    #[test]
    fn notifications_are_spawned_only_with_the_switch_on() {
        let dir = scratch("notify-spawn");
        fake_bin(&dir, "notify-send");
        let mut menu = SystemMenu::load_at(&dir.join("prefs.json"), None, &[dir.clone()]);
        assert!(!menu.notify("título", "corpo"), "desligado não dispara");
        menu.notifications = true;
        assert!(menu.notify("título", "corpo"), "ligado dispara notify-send");
        let _ = fs::remove_dir_all(dir);
    }
}
