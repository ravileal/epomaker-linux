#[cfg(test)]
mod tests {
    use crate::backup_page::{restore_header_pill, restore_warning_text};
    use crate::click_assist::ClickSide;
    use crate::keyboard::{
        cap, grid_columns, grid_shift, physical_legends, read_button_enabled, CustomSub,
        EditorTab, KeyMenu, KeyboardPage, LayerView,
    };
    use crate::mouse_diagram::MousePart;
    use crate::mouse_page::{
        mouse_before_text, mouse_field_name_pt, mouse_write_allowed, MouseView,
    };
    use crate::prelude::*;
    use crate::settings_page::{setting_before_text, setting_write_allowed, SettingsView};
    use crate::sysmenu::{CloseAction, MenuSignals};

    /// The GUI's own sources, concatenated: a label can live on any page
    /// module, so a vocabulary/scroll test must read all of them.
    fn sources() -> String {
        [
            include_str!("app.rs"),
            include_str!("keyboard.rs"),
            include_str!("macro_page.rs"),
            include_str!("fn_page.rs"),
            include_str!("mouse_page.rs"),
            include_str!("settings_page.rs"),
            include_str!("screen_page.rs"),
            include_str!("backup_page.rs"),
            include_str!("keytest_page.rs"),
            include_str!("mousetest_page.rs"),
            include_str!("rawtest_page.rs"),
            include_str!("localsettings_page.rs"),
            include_str!("about_page.rs"),
            include_str!("calibration_page.rs"),
            include_str!("remap_page.rs"),
            include_str!("click_assist.rs"),
            include_str!("switch_type.rs"),
        ]
        .join("\n")
    }

    #[test]
    fn a_click_on_a_key_selects_that_slot_and_not_its_neighbour() {
        // The mapping the grid paints is the same one the editor reads.
        for key in layout::HE65_KEYS {
            assert_eq!(
                layout::key_for_slot(key.slot).map(|geo| geo.slot),
                Some(key.slot)
            );
        }
    }

    /// The dialog the window opens is the proven slot frame, byte for byte:
    /// the redesign touched the drawing, not the write.
    #[test]
    fn the_slot_dialog_still_shows_the_proven_frame() {
        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0, 0, 0, 0],
            after: [0x00, 0x00, 0x0a, 0x00],
            dry_run: true,
        };
        let head: Vec<String> = plan
            .frame_hex()
            .split(' ')
            .take(12)
            .map(str::to_string)
            .collect();
        assert_eq!(
            head.join(" "),
            "0a 00 0c 00 00 01 00 e8 00 00 0a 00",
            "o frame do diálogo é o frame provado no hardware"
        );
        assert_eq!(plan_frame(&plan), "perfil 1 · tecla 12");
    }

    /// The small-window banner is the vendor's minimum: 1280×720 is fine, one
    /// pixel under on either side raises the advisory, and the text never says
    /// the operation is blocked.
    #[test]
    fn a_small_window_raises_the_vendor_advisory_without_blocking() {
        assert!(window_warning(egui::vec2(1280.0, 720.0)).is_none());
        assert!(window_warning(egui::vec2(1920.0, 1080.0)).is_none());

        for size in [
            egui::vec2(1279.0, 720.0),
            egui::vec2(1280.0, 719.0),
            egui::vec2(900.0, 600.0),
        ] {
            let line = window_warning(size).expect("abaixo do mínimo");
            assert!(line.contains("1280×720"), "{line}");
            assert!(line.contains("nada é bloqueado"), "{line}");
            assert!(line.contains("aviso"), "{line}");
        }
        assert_eq!(MIN_WINDOW, (1280.0, 720.0));
    }

    /// Every unverified screen stays behind the switch; the verified one does
    /// not need it.
    #[test]
    fn only_the_unverified_screens_sit_behind_the_switch() {
        assert!(!Tab::Keymap.is_unverified());
        assert!(!Tab::Backup.is_unverified());
        assert!(Tab::Screen.is_unverified());
        assert!(!Tab::About.is_unverified());
        // The raw tests observe the kernel input stream: nothing to prove on
        // the wire, so no "unverified in hardware" seal.
        assert!(!Tab::KeyTest.is_unverified());
        assert!(!Tab::MouseTest.is_unverified());
        // The import path in Configurações locais writes through restore.
        assert!(Tab::LocalSettings.is_unverified());
        for tab in [
            Tab::Macro,
            Tab::Fn,
            Tab::Mouse,
            Tab::Recoil,
            Tab::Remap,
            Tab::Calibration,
            Tab::Settings,
            Tab::Screen,
            Tab::LocalSettings,
        ] {
            assert!(tab.is_unverified(), "{} deveria estar marcada", tab.label());
        }
        // The sidebar shows all fifteen sections, in order, once each.
        let mut labels: Vec<&str> = Tab::NAV.iter().map(|tab| tab.label()).collect();
        labels.dedup();
        assert_eq!(
            labels,
            [
                "Teclado",
                "Mouse",
                "Recuo",
                "Remapeamento",
                "Teste de teclado",
                "Teste de mouse",
                "Macro",
                "Fn",
                "Iluminação",
                "Calibração",
                "Ajustes",
                "Tela",
                "Backup",
                "Configurações locais",
                "Sobre",
            ]
        );
    }

    #[test]
    fn the_about_page_declares_the_three_absences_by_scope() {
        let names: Vec<&str> = crate::about_page::OUT_OF_SCOPE
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            names,
            [
                "Conta e galeria",
                "Modo de recuperação",
                "Aparência clara/escura"
            ]
        );
        let reasons: Vec<&str> = crate::about_page::OUT_OF_SCOPE
            .iter()
            .map(|(_, reason)| *reason)
            .collect();
        assert!(
            reasons[0].contains("não existe nuvem"),
            "conta/galeria é recusada por não haver nuvem"
        );
        assert!(
            reasons[1].contains("bootloader") && reasons[1].contains("brick"),
            "recuperação é recusada por ser bootloader com risco de brick"
        );
        assert!(
            reasons[2].contains("não há seletor de tema") && reasons[2].contains("tema escuro"),
            "aparência é recusada por não existir tema escuro no app oficial"
        );
        let sources = sources();
        for name in names {
            assert!(sources.contains(name), "o Sobre precisa nomear {name}");
        }
    }

    #[test]
    fn the_new_pages_are_in_the_router_and_keep_writing_off_by_default() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let app = GuiApp::for_test();
        assert!(app.dry_run, "o construtor continua em dry-run");
        assert!(!app.advanced, "nada novo libera escrita por padrão");
        assert!(Tab::NAV.contains(&Tab::KeyTest));
        assert!(Tab::NAV.contains(&Tab::MouseTest));
        assert!(Tab::NAV.contains(&Tab::LocalSettings));
        // As duas telas novas entram no roteador com ícones existentes.
        assert!(Tab::NAV.contains(&Tab::Remap));
        assert!(Tab::NAV.contains(&Tab::Calibration));
        assert_eq!(Tab::Remap.icon(), Icon::Mouse);
        assert_eq!(Tab::Calibration.icon(), Icon::Fn);
        // A tela de recuo entrou depois do Mouse e usa um ícone existente.
        assert!(Tab::NAV.contains(&Tab::Recoil));
        assert_eq!(Tab::Recoil.icon(), Icon::Macro);
        assert!(Tab::Recoil.is_unverified());
        assert_eq!(
            Tab::NAV.len(),
            15,
            "doze antigas + Recuo + Remapeamento + Calibração"
        );
        // The two observation pages never name a write engine (the test body
        // itself names the forbidden strings, so only the page code is read).
        let raw = include_str!("keytest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        let mouse = include_str!("mousetest_page.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        for source in [raw, mouse] {
            assert!(!source.contains("can_send"));
            assert!(!source.contains("ConfirmAction"));
        }
    }

    #[test]
    fn the_editor_has_four_tabs_and_the_vendor_sub_rows_in_order() {
        let tabs: Vec<&str> = EditorTab::ALL.iter().map(|tab| tab.label()).collect();
        assert_eq!(
            tabs,
            [
                "Teclas personalizadas",
                "Chaves magnéticas",
                "Teclas avançadas",
                "Outras configurações",
            ]
        );
        // Travel is a sub-section of the magnetic tab, not a tab of its own.
        assert!(!tabs.iter().any(|tab| tab.eq_ignore_ascii_case("travel")));
        let subs: Vec<&str> = CustomSub::ALL.iter().map(|sub| sub.label()).collect();
        assert_eq!(
            subs,
            [
                "Combo de teclas",
                "Esquema de teclas",
                "Funções",
                "Desabilitar tecla"
            ]
        );
        // A primeira sub-aba do fornecedor segue sendo a de combos; só o rótulo
        // mudou para pt-BR, o termo do fornecedor ficou no tooltip.
        // Combo Keys is the page the editor opens on, as in the vendor app.
        assert_eq!(KeyboardPage::default().custom_sub, CustomSub::ComboKeys);
    }

    #[test]
    fn the_character_grid_is_six_fixed_columns_with_the_shift_legend() {
        assert_eq!(grid_columns(1440.0), 6);
        assert_eq!(grid_columns(320.0), 6);
        assert_eq!(grid_shift("7"), Some("&"));
        assert_eq!(grid_shift("2"), Some("@"));
        assert_eq!(grid_shift("3"), Some("#"));
        assert_eq!(grid_shift("A"), None);
        let (main, shift) = physical_legends("2@");
        assert_eq!(main, "2");
        assert_eq!(shift, Some("@"));
        assert_eq!(physical_legends("Space"), ("", None));
        assert_eq!(physical_legends("↑"), ("↑", None));
        assert_eq!(physical_legends("Esc"), ("Esc", None));
    }

    #[test]
    fn the_fn_fixture_fills_the_number_row_and_stays_labelled() {
        let image = fn_fixture_image();
        assert_eq!(image.len(), 512);
        let slots = fnpage::decode_image(&image).unwrap();
        assert_eq!(slots[7], KeySlot::Hid { usage: 0x3A });
        assert_eq!(slots[73], KeySlot::Hid { usage: 0x45 });
        assert_eq!(slots[90], KeySlot::Consumer { usage: 0x00E9 });
        assert_eq!(slots[0], KeySlot::None, "o resto fica transparente");
    }

    #[test]
    fn cap_shortens_only_what_does_not_fit() {
        assert_eq!(cap("A", 1.0, 40.0), "A");
        assert!(cap("transparente", 1.0, 40.0).chars().count() <= 6);
    }

    #[test]
    fn the_demo_board_is_the_captured_pair() {
        let board = demo_board();
        assert_eq!(board.usb(), "3151:5030");
        assert_eq!(board.family_key, Some("gen2"));
        assert!(!board.is_unique());
    }

    // ---------------------------------------------------- hardening (onda 1)

    fn mouse_plan(dry_run: bool) -> MousePlan {
        MousePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            field: Field::Debounce,
            frame: [0u8; 64],
            before: MouseValue::Byte(4),
            expected: MouseValue::Byte(8),
            dry_run,
        }
    }

    fn setting_plan(dry_run: bool) -> SettingPlan {
        SettingPlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            family: royuan_codec::Family::Gen2,
            knob: SettingKnob::Debounce(8),
            frame: [0u8; 64],
            before: Some(SettingValue::Byte(4)),
            dry_run,
        }
    }

    fn macro_plan(dry_run: bool) -> MacroWritePlan {
        MacroWritePlan::prepare(
            0x3151,
            0x5030,
            "EPOMAKER HE65 V2",
            0,
            "",
            &macros::example_text(0),
            dry_run,
        )
        .expect("o exemplo local é um plano válido")
    }

    fn restore_preview() -> RestorePreview {
        RestorePreview {
            path: PathBuf::from("/tmp/3151-5030-1.json"),
            family: "ROYUAN gen2".to_string(),
            model: "EPOMAKER HE65 V2".to_string(),
            regions: Vec::new(),
            first_frame: None,
            keymap_pages: 0,
        }
    }

    #[test]
    fn the_window_starts_in_dry_run_and_the_dialog_offers_simulation() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let app = GuiApp::for_test();
        assert!(app.dry_run, "dry-run é o padrão do construtor");
        assert!(!app.advanced);
        assert_eq!(confirm_send_label(true), "Simular (nada é enviado)");
        assert_eq!(confirm_send_label(false), "Enviar frame");
    }

    #[test]
    fn gate_write_allows_simulation_but_refuses_a_real_write_without_advanced() {
        assert_eq!(gate_write(false, false), Err(Refusal::AdvancedOff));
        assert!(gate_write(false, true).is_ok(), "simular não toca o HID");
        assert!(gate_write(true, false).is_ok());
    }

    #[test]
    fn every_unverified_execute_refuses_a_real_write_with_advanced_off() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.advanced = false;
        app.pages.macro_page.macro_source = Some(Source::Device);

        app.execute_mouse_write(mouse_plan(false));
        app.execute_setting_write(setting_plan(false));
        app.execute_macro_write(macro_plan(false));
        app.start_restore(restore_preview(), false);

        assert!(app.job.is_none(), "nenhum worker pode ser criado");
        assert!(
            app.pages.mouse.last_mouse.is_none(),
            "nenhum resultado de mouse pode existir"
        );
        assert!(app.pages.settings.last_setting.is_none());
        assert!(app.pages.macro_page.macro_outcome.is_none());
        let refusals: Vec<&(bool, String)> = app
            .status
            .iter()
            .filter(|(ok, text)| !ok && text.contains("avançado"))
            .collect();
        assert_eq!(refusals.len(), 4, "{}", app.status.len());
    }

    #[test]
    fn start_is_single_flight_and_keeps_the_running_job() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let (_tx, rx) = channel();
        app.start("primeiro", rx).expect("o primeiro job entra");
        let (_tx2, rx2) = channel();
        let error = app
            .start("segundo", rx2)
            .expect_err("o segundo tem de ser recusado");
        assert!(error.contains("primeiro"), "{error}");
        assert_eq!(
            app.job.as_ref().map(|job| job.label.as_str()),
            Some("primeiro")
        );
    }

    #[test]
    fn an_execute_while_a_job_runs_does_not_replace_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.advanced = true;
        let (_tx, rx) = channel();
        app.job = Some(Job {
            label: "leitura em andamento".to_string(),
            rx,
            cancel: None,
            progress: None,
        });

        app.execute_mouse_write(mouse_plan(false));

        assert_eq!(
            app.job.as_ref().map(|job| job.label.as_str()),
            Some("leitura em andamento")
        );
        assert!(app.pages.mouse.last_mouse.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("andamento"))
            .unwrap_or(false));
    }

    #[test]
    fn a_macro_fixture_is_refused_until_the_slot_is_read_from_the_board() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.advanced = true;
        app.load_sample();
        // Even if an earlier board read set the global source, the editor
        // itself is the fixture; its provenance is what gates the save.
        app.pages.macro_page.macro_source = Some(Source::Device);
        assert_eq!(
            app.pages
                .macro_page
                .macro_editor
                .as_ref()
                .map(|editor| &editor.source),
            Some(&Source::Capture)
        );

        app.open_confirm_for_macro();
        assert!(
            app.confirm.is_none(),
            "o fixture não pode abrir confirmação"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("leia o slot da placa antes de gravar"))
            .unwrap_or(false));

        app.pages.macro_page.macro_source = None;
        app.execute_macro_write(macro_plan(false));
        assert!(app.job.is_none(), "nenhuma página pode sair");
        assert!(app.pages.macro_page.macro_outcome.is_none());
    }

    #[test]
    fn changing_the_profile_discards_the_old_layer_and_blocks_the_plan() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        assert_eq!(app.profile, 0);
        assert!(
            app.pages.keyboard.layer.is_some(),
            "a captura preenche o perfil 1"
        );

        app.set_profile(1);
        assert_eq!(app.profile, 1);
        assert!(
            app.pages.keyboard.layer.is_none(),
            "os slots do perfil anterior não ficam"
        );
        assert!(app.pages.keyboard.selected_slot.is_none());

        app.pages.keyboard.selected_slot = Some(41);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("não lido"))
            .unwrap_or(false));
    }

    #[test]
    fn a_layer_from_another_profile_never_builds_a_plan() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let bytes = layout::real_read();
        app.pages.keyboard.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        app.profile = 1;
        app.pages.keyboard.selected_slot = Some(41);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("a grade em tela é do perfil 1"))
            .unwrap_or(false));
    }

    #[test]
    fn select_slot_never_panics_outside_the_128_slots() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.select_slot(200);
        assert_eq!(app.pages.keyboard.selected_slot, Some(200));
        assert_eq!(app.pages.keyboard.choice, UsageCode::Transparent);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("fora da camada"))
            .unwrap_or(false));
    }

    #[test]
    fn a_capture_layer_cannot_build_a_real_write_plan() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.boards = vec![demo_board()];
        app.selection = Some(Selection::Device(0));
        let bytes = layout::real_read();
        app.pages.keyboard.layer = Some(LayerView::from_bytes(Source::Capture, 0, &bytes));
        app.profile = 0;
        app.pages.keyboard.selected_slot = Some(41);
        app.dry_run = false;
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("captura embutida"))
            .unwrap_or(false));
    }

    #[test]
    fn a_screen_ack_that_is_missing_or_wrong_is_not_success() {
        let (ok, text) = screen_note_fields(false, false, None, 3, 12);
        assert!(!ok, "sem ack não é sucesso");
        assert!(text.contains("sem confirmação"), "{text}");

        let (ok, _) = screen_note_fields(
            false,
            false,
            Some("resposta aa bb — limpeza não confirmada"),
            1,
            5,
        );
        assert!(!ok, "ack textual de falha não pode pintar verde");

        let (ok, _) = screen_note_fields(
            false,
            false,
            Some("AC AA AA 55 55 — limpeza confirmada pelo painel"),
            1,
            5,
        );
        assert!(ok);

        let (ok, _) = screen_note_fields(true, false, None, 0, 0);
        assert!(ok, "simulação não é falha");
    }

    #[test]
    fn a_restore_report_renders_one_line_per_region_and_flags_unverifiable() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use epomaker_ops::RegionRestoreLine;

        let report = RestoreReport {
            lines: vec![
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Identity,
                    outcome: RegionRestore::Verified,
                    writes: 0,
                    bytes: 8,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::KeymapLayers,
                    outcome: RegionRestore::Restored,
                    writes: 40,
                    bytes: 2048,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Macros,
                    outcome: RegionRestore::FillerNormalized {
                        bytes: 12,
                        first_offset: 4,
                    },
                    writes: 230,
                    bytes: 12_800,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Settings,
                    outcome: RegionRestore::Unverifiable {
                        reason: "leitura de conferência voltou como eco".to_string(),
                    },
                    writes: 1,
                    bytes: 8,
                },
                RegionRestoreLine {
                    kind: epomaker_ops::RegionKind::Lighting,
                    outcome: RegionRestore::Skipped {
                        reason: "não suportada".to_string(),
                    },
                    writes: 0,
                    bytes: 0,
                },
            ],
        };

        let notes = restore_notes(&report);
        assert_eq!(notes.len(), report.lines.len(), "uma linha por região");
        assert!(notes
            .iter()
            .any(|(ok, text)| *ok && text.contains("keymap_layers")));
        let settings = notes
            .iter()
            .find(|(_, text)| text.contains("settings"))
            .expect("settings tem linha");
        assert!(
            !settings.0,
            "Unverifiable não pode ser verde: {}",
            settings.1
        );

        let mut app = GuiApp::for_test();
        app.handle(Msg::Restored(Ok(report)));
        assert!(app.pages.backup.restore_report.is_some());
        // Um plano de restauração publica um aviso único, não uma linha por
        // região; a divergência de qualquer região deixa o aviso vermelho.
        assert_eq!(app.status.len(), 1, "um plano, um aviso: {:?}", app.status);
        let (ok, text) = app.status.last().expect("o aviso saiu");
        assert!(!ok, "restauração incompleta não é sucesso: {text}");
        assert!(text.contains("restauração parcial"), "{text}");
    }

    // ------------------------------------------- honestidade (onda 2)

    #[test]
    fn a_snapshot_without_fields_reads_dash_and_locks_every_write() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages.mouse.mouse_view = Some(MouseView::empty());
        app.handle(Msg::Mouse(Ok(MouseSnapshot::default())));
        let view = app.pages.mouse.mouse_view.as_ref().expect("view existe");

        assert!(!view.read_any(), "snapshot vazio não é leitura");
        assert_eq!(mouse_before_text(view, Field::Dpi), "—");
        assert_eq!(mouse_before_text(view, Field::Debounce), "—");
        for field in Field::ALL {
            assert!(
                !mouse_write_allowed(view, field, true),
                "{} não pode ficar gravável sem leitura",
                field.name()
            );
        }
    }

    #[test]
    fn a_settings_snapshot_without_blocks_reads_dash_and_locks_writes() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages.settings.settings_view = Some(SettingsView::empty());
        app.handle(Msg::Settings(Ok(SettingsSnapshot::default())));
        let view = app
            .pages
            .settings
            .settings_view
            .as_ref()
            .expect("view existe");

        assert!(!view.read_any());
        assert_eq!(setting_before_text(view, &SettingKnob::Debounce(0)), "—");
        assert!(!setting_write_allowed(
            view,
            &SettingKnob::Debounce(2),
            true
        ));
    }

    /// A tabela de parâmetros só tem os seis campos do modelo, e o filtro
    /// reduz por nome, faixa ou nota, sem inventar linha nenhuma.
    #[test]
    fn the_generic_parameter_table_lists_only_model_fields_and_filters() {
        use crate::settings_page::{setting_fields, SETTING_FIELDS};
        assert_eq!(SETTING_FIELDS.len(), 6);
        let kinds: Vec<crate::settings::SettingKind> =
            SETTING_FIELDS.iter().map(|spec| spec.kind).collect();
        assert_eq!(
            kinds,
            vec![
                crate::settings::SettingKind::Profile,
                crate::settings::SettingKind::Debounce,
                crate::settings::SettingKind::Sleep,
                crate::settings::SettingKind::AutoOs,
                crate::settings::SettingKind::KbOption,
                crate::settings::SettingKind::ReportRate,
            ],
            "as seis linhas são os seis campos que o modelo lê e escreve"
        );

        assert_eq!(setting_fields("").len(), 6, "filtro vazio mostra todos");
        assert_eq!(setting_fields("   ").len(), 6);
        let debounce = setting_fields("DEBOUNCE");
        assert_eq!(debounce.len(), 1);
        assert_eq!(debounce[0].kind, crate::settings::SettingKind::Debounce);
        assert_eq!(
            setting_fields("ms")[0].kind,
            crate::settings::SettingKind::Debounce
        );
        assert_eq!(
            setting_fields("gen2")[0].kind,
            crate::settings::SettingKind::ReportRate,
            "a nota também filtra"
        );
        assert!(setting_fields("campo que não existe").is_empty());
    }

    #[test]
    fn a_refused_field_keeps_dash_while_a_read_one_shows_its_value() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages.mouse.mouse_view = Some(MouseView::empty());
        let snapshot = MouseSnapshot {
            debounce: Some(4),
            ..MouseSnapshot::default()
        };
        app.handle(Msg::Mouse(Ok(snapshot)));
        let view = app.pages.mouse.mouse_view.as_ref().expect("view existe");

        assert_eq!(mouse_before_text(view, Field::Debounce), "4");
        assert_eq!(
            mouse_before_text(view, Field::Polling),
            "—",
            "o campo não lido não herda valor nenhum"
        );
        assert!(mouse_write_allowed(view, Field::Debounce, true));
        assert!(!mouse_write_allowed(view, Field::Polling, true));
    }

    #[test]
    fn the_demo_fixture_is_labelled_as_a_local_example() {
        let view = MouseView::fixture(None);
        assert_eq!(view.source, Source::Capture);
        assert!(view.read_any());
        assert_ne!(mouse_before_text(&view, Field::Dpi), "—");
    }

    /// O rascunho do "salvar esquema completo" leva as seis áreas, inclusive
    /// sleep e KB option, que os cartões por área não editam.
    #[test]
    fn the_complete_schema_draft_carries_all_six_settings_areas() {
        let view = SettingsView::fixture();
        let draft = view.schema_draft();
        assert_eq!(draft.profile, view.draft.profile);
        assert_eq!(draft.debounce, view.draft.debounce);
        assert_eq!(draft.sleep, view.draft.sleep);
        assert_eq!(draft.auto_os, view.draft.auto_os);
        assert_eq!(draft.kboption, view.draft.kboption);
        assert_eq!(draft.report_rate, view.draft.rate.map(|rate| rate.index()));
        assert_eq!(draft.sleep.time_bt, 120, "sleep vai junto");
        assert_eq!(draft.report_rate, Some(3), "report rate vai junto");
    }

    #[test]
    fn the_proven_settings_note_names_this_board_only_for_the_measured_pair() {
        let here = settings_proven_note(0x3151, 0x5030);
        let elsewhere = settings_proven_note(0x3151, 0x5047);
        assert!(here.contains("nesta placa"), "{here}");
        assert!(elsewhere.contains("não foi medido"), "{elsewhere}");
        assert!(!elsewhere.contains("respondem nesta placa"), "{elsewhere}");
    }

    #[test]
    fn the_proven_card_only_claims_this_plate_for_the_measured_pair() {
        let (title, _) = proven_card_header(0x3151, 0x5030);
        assert_eq!(title, "Provado nesta placa");
        let (title, subtitle) = proven_card_header(0x3151, 0x5047);
        assert!(title.contains("HE65 V2"), "{title}");
        assert!(subtitle.contains("não foi medido"), "{subtitle}");
        assert!(proven_pair(0x3151, 0x5030));
        assert!(!proven_pair(0x3151, 0x5047));
    }

    #[test]
    fn the_screen_and_the_modal_number_the_profile_the_same_way() {
        assert_eq!(profile_label(None), "—");
        assert_eq!(profile_label(Some(0)), "1");
        assert_eq!(profile_label(Some(3)), "4");

        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0; 4],
            after: [0, 0, 0x0a, 0],
            dry_run: true,
        };
        assert!(plan_frame(&plan).contains("perfil 1"));
        assert_eq!(profile_label(Some(plan.profile)), "1");
    }

    #[test]
    fn the_restore_warning_is_visible_with_the_switch_on_or_off() {
        for advanced in [false, true] {
            let text = restore_warning_text(advanced);
            assert!(text.contains("verificado") || text.contains("verificada"));
            assert!(!text.is_empty());
        }
        assert!(!restore_header_pill(false));
        assert!(restore_header_pill(true));
    }

    #[test]
    fn reading_from_the_board_is_disabled_in_the_demo() {
        assert!(!read_button_enabled(true, false));
        assert!(read_button_enabled(false, false));
        assert!(!read_button_enabled(false, true));
    }

    #[test]
    fn the_embedded_capture_forces_the_safe_switch_and_says_so() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.dry_run = false;
        app.enter_demo();
        assert!(app.dry_run, "a captura não pode deixar o dry-run desligado");
        assert!(matches!(app.confirm, None));
        // The dialog exists as a distinct action.
        let confirm = Confirmed::new(ConfirmAction::DemoCapture, confirm_view_demo_capture());
        assert!(matches!(confirm.action(), ConfirmAction::DemoCapture));
        assert_eq!(confirm.view().primary, "Trocar para a captura");
    }

    #[test]
    fn a_missing_native_dialog_explains_itself_and_a_typed_path_still_works() {
        let mut path = "/tmp/a.png".to_string();
        let mut error = None;
        let picked = apply_pick(
            &mut path,
            &mut error,
            PickOutcome::Unavailable(picker_unavailable_message(false)),
        );
        assert!(!picked);
        assert_eq!(path, "/tmp/a.png", "o caminho digitado não é apagado");
        let message = error.expect("erro visível");
        assert!(message.contains("zenity"), "{message}");
        assert!(message.contains("digite o caminho"), "{message}");

        let mut error = Some("antigo".to_string());
        let picked = apply_pick(
            &mut path,
            &mut error,
            PickOutcome::Picked("/tmp/b.png".to_string()),
        );
        assert!(picked);
        assert_eq!(path, "/tmp/b.png");
        assert!(error.is_none());

        let mut path = "/tmp/a.png".to_string();
        let mut error = None;
        assert!(!apply_pick(&mut path, &mut error, PickOutcome::Cancelled));
        assert_eq!(path, "/tmp/a.png");
        assert!(error.is_none());
        assert!(picker_unavailable_message(true).contains("pasta"));
    }

    #[test]
    fn the_keyboard_page_scrolls_vertically() {
        let source = sources();
        assert!(source.contains("id_salt(\"pagina-teclado\")"));
        assert!(source.contains("ScrollArea::vertical()"));
    }

    #[test]
    fn the_mouse_vocabulary_is_pt_br_with_the_technical_term_once() {
        for field in Field::ALL {
            let name = mouse_field_name_pt(field);
            assert!(!name.is_empty());
        }
        assert!(mouse_field_name_pt(Field::Polling).contains("taxa de polling"));
        assert!(mouse_field_name_pt(Field::MotionSync).contains("sincronia de movimento"));
        assert!(mouse_field_name_pt(Field::KillMode).contains("modo de resposta máxima"));
        // The sleep row and the screen-demo note are pinned on their resolved
        // pt-BR text, not on a literal surviving in some page's source.
        let sleep_title = rust_i18n::t!("settings.row.sleep_title", locale = "pt-BR");
        assert_eq!(sleep_title.as_ref(), "tempo de suspensão (sleeptime)");
        let demo_note = rust_i18n::t!("app.screen_demo_loaded_debug", locale = "pt-BR");
        assert!(
            demo_note.contains("painel 320×172"),
            "o sinal de multiplicação é ×: {demo_note}"
        );
    }

    /// The demo note is resolved inside `new_inner`, before the real window
    /// applies `detect()`: on the real path it must be re-resolved in the
    /// detected locale (no duplicate status entry), while the pinned
    /// test path (`for_test`/`new_inner` direct) keeps the pt-BR note.
    #[test]
    fn the_demo_startup_note_is_re_resolved_after_detect_on_the_real_path() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let startup_text = |app: &GuiApp| {
            app.status
                .last()
                .map(|(_, text)| text.clone())
                .expect("startup note")
        };
        // Pinned path: new_inner pins pt-BR before enter_demo resolves.
        let pinned = GuiApp::new_inner(Theme::official(), vec![]);
        let pinned_text = startup_text(&pinned);
        let pt_clean = rust_i18n::t!("app.demo_local_loaded", locale = "pt-BR");
        let pt_debug = rust_i18n::t!("app.demo_capture_note", locale = "pt-BR");
        assert!(
            pinned_text == pt_clean.as_ref() || pinned_text == pt_debug.as_ref(),
            "pinned note should be pt-BR: {pinned_text}"
        );
        // Real path: detect applies en, refresh re-resolves in place.
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        let entries = app.status.len();
        crate::i18n::set(crate::i18n::Locale::En);
        app.refresh_startup_notes();
        assert_eq!(app.status.len(), entries, "refresh não duplica a nota");
        let en_text = startup_text(&app);
        let en_clean = rust_i18n::t!("app.demo_local_loaded");
        let en_debug = rust_i18n::t!("app.demo_capture_note");
        assert!(
            en_text == en_clean.as_ref() || en_text == en_debug.as_ref(),
            "post-detect note should be en: {en_text}"
        );
        assert!(
            en_clean.contains("local example loaded"),
            "clean demo note in en: {en_clean}"
        );
        crate::i18n::set(crate::i18n::Locale::PtBr);
    }

    #[test]
    fn cancelling_a_screen_job_interrupts_it_and_releases_the_slot() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let token = CancelToken::new();
        let (tx, rx) = channel();
        app.start_cancellable("planejando a animação (0 quadros)", rx, Some(token.clone()))
            .expect("o slot estava livre");
        assert!(!token.is_cancelled());

        app.cancel_job();
        assert!(token.is_cancelled(), "o botão dispara o CancelToken");
        assert!(
            app.job.is_some(),
            "o slot segue reservado até o worker parar"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| *ok && text.contains("cancelamento pedido"))
            .unwrap_or(false));

        tx.send(Msg::ScreenProgress { done: 2, total: 5 }).unwrap();
        app.poll(None);
        let job = app.job.as_ref().expect("progresso não libera o slot");
        assert_eq!(job.progress, Some((2, 5)));
        assert!(job.label_with_progress().contains("(2/5)"));

        tx.send(Msg::ScreenPlanned(Err(
            "planejamento cancelado: nenhum byte foi enviado à tela".to_string(),
        )))
        .unwrap();
        app.poll(None);
        assert!(
            app.job.is_none(),
            "o job é liberado quando o worker responde"
        );
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("cancelado"))
            .unwrap_or(false));
    }

    #[test]
    fn a_worker_that_dies_without_an_answer_frees_the_slot_and_says_so() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let (_tx, rx) = channel();
        app.start("job órfão", rx).unwrap();
        drop(_tx);
        app.poll(None);
        assert!(app.job.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("sem resposta"))
            .unwrap_or(false));
    }

    #[test]
    fn every_write_gate_refuses_end_to_end_without_opening_hid() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.dry_run = false;
        app.advanced = false;

        // Three unverified paths, each with a real plan: the switch is the
        // first refusal and no worker may be created.
        app.execute_mouse_write(mouse_plan(false));
        app.execute_setting_write(setting_plan(false));
        app.execute_macro_write(macro_plan(false));
        assert!(app.job.is_none(), "nenhum worker pode nascer de uma recusa");
        let advanced_refusals = app
            .status
            .iter()
            .filter(|(ok, text)| !ok && text.contains("avançado"))
            .count();
        assert_eq!(advanced_refusals, 3, "{:?}", app.status);

        // With the switch on, the slot write still refuses a capture layer:
        // the gate checks provenance at send time, not only when the dialog
        // opened.
        app.advanced = true;
        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 12,
            before: [0x00, 0x00, 0x0A, 0x00],
            after: [0x00, 0x00, 0x29, 0x00],
            dry_run: false,
        };
        assert_eq!(
            app.pages.keyboard.layer.as_ref().map(|layer| &layer.source),
            Some(&Source::Capture),
            "o fixture começa na captura embutida"
        );
        app.execute_slot_write(plan);
        assert!(app.job.is_none());
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("captura embutida"))
            .unwrap_or(false));
    }

    /// Pinta uma página como a janela faria, sem backend nem HID: dois quadros
    /// bastam para a textura/cache da prévia estabilizar.
    fn paint(app: &mut GuiApp, mut page: impl FnMut(&mut GuiApp, &mut egui::Ui)) {
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            egui::CentralPanel::default().show(&ctx, |ui| {
                page(app, ui);
            });
            let _ = ctx.end_pass();
        }
    }

    #[test]
    fn the_perkey_editor_paints_and_its_dialog_is_dry_run() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = true;
        app.pages.screen.perkey.paint(1, [0x20, 0x80, 0x40]);
        // O cartão inteiro: cor, quadros, prévia, grade e traço livre.
        paint(&mut app, |app, ui| app.screen_tab(ui));
        assert_eq!(
            app.pages.screen.perkey.current().color(1),
            Some([0x20, 0x80, 0x40])
        );
        // "Enviar por tecla…" é o mesmo caminho de confirmação das outras
        // telas: plano dry-run e nada aberto no HID.
        app.open_confirm_for_perkey();
        let confirmed = app.confirm.take().expect("o diálogo abriu");
        match confirmed.plan() {
            ConfirmAction::Screen(plan) => {
                assert!(plan.dry_run);
                assert_eq!(plan.panel.width, 320);
                assert!(plan.total_pages > 0);
            }
            other => panic!("diálogo errado: {other:?}"),
        }
    }

    #[test]
    fn the_screen_image_card_paints_the_size_editor_and_the_free_canvas() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = true;
        let loaded = crate::screen::LoadedImage {
            width: 64,
            height: 32,
            rgb: vec![0x40; 64 * 32 * 3],
        };
        app.pages.screen.screen_form.image.path = "exemplo.png".to_string();
        app.pages.screen.screen_form.image.preview = Some(crate::screen_page::ScreenPreview {
            path: "exemplo.png".to_string(),
            loaded,
            texture: None,
        });
        assert!(app.screen_panel().is_some());
        paint(&mut app, |app, ui| app.screen_tab(ui));
        // O canvas livre foi inicializado no painel publicado, sem plano.
        let placement = app
            .pages
            .screen
            .image_placement
            .expect("canvas livre da imagem");
        assert_eq!(placement.panel(), (320, 172));
        assert!(placement.size().0 > 0);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn the_screen_playback_layers_and_library_paint_and_save_create_only() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = true;
        // A taxa é derivada do atraso: 25 fps vira 40 ms no quadro atual.
        assert_eq!(crate::screen::delay_from_fps(25.0), Ok(40));
        app.pages.screen.perkey.set_delay(0, 20).expect("atraso");
        // Duas camadas e a borracha: o cartão inteiro precisa pintar.
        app.pages.screen.perkey.paint(1, [0x10, 0x20, 0x30]);
        app.pages.screen.perkey.add_layer().expect("camada");
        app.pages.screen.perkey.paint(1, [0x40, 0x50, 0x60]);
        app.pages.screen.tool = crate::perkey::Tool::Eraser;
        app.pages.screen.perkey.erase(1);
        paint(&mut app, |app, ui| app.screen_tab(ui));
        assert_eq!(
            app.pages.screen.perkey.current().color(1),
            Some([0x10, 0x20, 0x30]),
            "a borracha revelou a camada de baixo"
        );

        // Biblioteca em pasta própria do teste (sem tocar no HOME real).
        let dir = std::env::temp_dir().join(format!(
            "epomaker-gui-app-works-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        app.pages.screen.works_dir = Some(dir.clone());
        app.pages.screen.art_name = "Teste App".to_string();
        app.pages.screen.art_description = "gravada pelo teste".to_string();
        app.save_screen_work();
        assert_eq!(
            app.pages.screen.works.len(),
            1,
            "{:?}",
            app.pages.screen.works_error
        );
        let path = dir.join("teste-app.json");
        assert!(path.exists(), "arquivo da obra");
        let doc = crate::artlib::load(&path).expect("hash confere");
        assert_eq!(doc.snapshot, app.pages.screen.perkey.snapshot());

        // Create-only: salvar de novo recusa e não toca no arquivo.
        let before = std::fs::read_to_string(&path).unwrap();
        app.save_screen_work();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(app
            .status
            .last()
            .map(|(ok, text)| !ok && text.contains("já existe"))
            .unwrap_or(false));

        // Mudar a arte e abrir a obra devolve o que estava no disco.
        app.pages.screen.perkey.clear_frame();
        assert_eq!(app.pages.screen.perkey.current().color(1), Some([0, 0, 0]));
        app.open_screen_work(&path);
        assert_eq!(
            app.pages.screen.perkey.current().color(1),
            Some([0x10, 0x20, 0x30])
        );
        assert_eq!(app.pages.screen.art_name, "Teste App");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A parada de animação, o cabeçalho e o contador de slots pintam juntos,
    /// sem backend e sem HID, com a lacuna de laço declarada na própria seção.
    #[test]
    fn the_animation_timing_and_the_slot_counter_paint_on_the_screen_tab() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = true;
        app.pages.screen.perkey.paint(1, [0x10, 0x20, 0x30]);
        let layer = app.pages.screen.perkey.add_layer().expect("camada");
        app.pages.screen.perkey.paint(2, [0x40, 0x50, 0x60]);
        assert_eq!(
            app.pages.screen.perkey.frames()[0].filled_in_layer(layer),
            Some(1)
        );
        paint(&mut app, |app, ui| app.screen_tab(ui));
        // O estado sobrevive ao frame: nenhum contador zerou o desenho.
        assert_eq!(
            app.pages.screen.perkey.frames()[0].filled_in_layer(0),
            Some(1)
        );
        assert!(crate::screen::set_timing(4, 40).line().contains("25.0 fps"));
    }

    /// A tabela de parâmetros e o cartão de esquema completo pintam com o
    /// estado da página (sem tocar no arquivo real do usuário).
    #[test]
    fn the_generic_parameters_and_the_global_save_paint() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Settings;
        app.advanced = true;
        app.ensure_settings_view();
        paint(&mut app, |app, ui| app.settings_tab(ui));
        assert!(app
            .pages
            .settings
            .settings_view
            .as_ref()
            .map(|view| view.read_any())
            .unwrap_or(false));

        let dir =
            std::env::temp_dir().join(format!("epomaker-gui-global-paint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        app.tab = Tab::LocalSettings;
        app.pages.localsettings.schemas =
            crate::localschemas::SchemaStore::empty(dir.join("schemas.json"));
        app.pages.localsettings.schemas_loaded = true;
        let id = app.pages.localsettings.schemas.create("Pintura").unwrap();
        app.pages.localsettings.select_schema(id);
        paint(&mut app, |app, ui| app.localsettings_tab(ui));
        // O primeiro clique arma, o segundo grava: o cartão existe e o estado
        // da página continua consistente depois do frame.
        assert!(app.pages.localsettings.global_arm.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_calibration_presets_and_assistant_paint_and_refuse_without_a_read() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Calibration;
        app.advanced = true;
        paint(&mut app, |app, ui| app.calibration_tab(ui));
        assert_eq!(
            app.pages.calibration.assistant.phase,
            crate::calibration_page::AssistantPhase::Idle
        );
        // Gen2 não tem 0x1D e o preset do fornecedor é travel/RT por tecla: a
        // tela recusa com o motivo, em vez de gravar um RT stab inventado.
        app.pages.calibration.kboption = None;
        app.apply_sensitivity_preset(crate::calibration_page::SENSITIVITY_PRESETS[0]);
        assert!(app.confirm.is_none());
        assert!(
            app.status
                .last()
                .map(|(ok, text)| !ok && text.contains("0x65") && text.contains("nada foi enviado"))
                .unwrap_or(false),
            "a recusa nomeia o caminho por tecla: {:?}",
            app.status.last()
        );
        // O cartão carrega o aviso do fornecedor sobre o gatilho.
        assert!(crate::calibration_page::TRIGGER_LOCK_NOTICE
            .contains("cannot adjust the trigger settings"));

        // A leitura do bloco continua disponível para os controles soltos.
        app.read_calibration_settings();
        assert!(app.pages.calibration.kboption.is_some());
        app.apply_sensitivity_preset(crate::calibration_page::SENSITIVITY_PRESETS[0]);
        assert!(app.confirm.is_none(), "gen2 não ganha frame de preset");

        // RT contínuo tem frame próprio (0x1B) e nenhuma leitura de volta.
        app.open_confirm_for_magnet(crate::calibration_page::MagnetAction::Stream(true));
        match app.confirm.take().expect("diálogo do stream").plan() {
            ConfirmAction::Magnet(plan) => {
                assert!(plan.dry_run);
                assert_eq!(plan.opcode(), 0x1B);
                assert_eq!(plan.frame[1], 1);
            }
            other => panic!("diálogo errado: {other:?}"),
        }

        // O assistente começa e para na primeira fase sem abrir HID.
        app.pages.calibration.assistant.start();
        paint(&mut app, |app, ui| app.calibration_tab(ui));
        assert_eq!(
            app.pages.calibration.assistant.phase,
            crate::calibration_page::AssistantPhase::Release
        );
    }

    #[test]
    fn the_gamer_fire_panel_paints_on_the_mouse_page() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::MouseDemo);
        app.tab = Tab::Remap;
        app.pages.remap.fixture();
        app.pages.remap.select(3);
        app.pages.remap.fire.target = 0x04;
        app.pages.remap.fire.delay_ms = 50;
        app.pages.remap.fire.repeat = 50;
        paint(&mut app, |app, ui| app.remap_tab(ui));
        assert!(app.pages.remap.fire.function().is_ok());
        // O painel escreve no rascunho; a confirmação continua sendo a única
        // porta de escrita.
        assert_eq!(
            app.pages.remap.fire.function().expect("munição"),
            ch585_codec::buttons::ButtonFunction::FireKey {
                target: 0x04,
                delay_ms: 50,
                repeat: 50,
            }
        );
    }

    #[test]
    fn the_click_assistant_and_the_macro_binder_paint_on_the_remap_page() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::MouseDemo);
        app.tab = Tab::Remap;
        app.pages.remap.fixture();
        app.pages.remap.select(2);
        app.pages.remap.click_side = ClickSide::Right;
        app.pages.remap.macro_id = 5;
        app.pages.remap.macro_mode = 1;
        paint(&mut app, |app, ui| app.remap_tab(ui));
        assert_eq!(app.pages.remap.click_side, ClickSide::Right);
        assert_eq!(app.pages.remap.macro_id, 5, "o id do painel macro persiste");
        assert_eq!(app.pages.remap.macro_mode, 1);
        // O diálogo de confirmação continua sendo a única porta de escrita:
        // pintar os dois painéis não abre plano nem toca o HID.
        assert!(app.pages.remap.last.is_none());
        assert!(app.confirm.is_none());
    }

    #[test]
    fn the_remap_function_section_paints_the_keycode_grid_and_the_quick_presets() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::MouseDemo);
        app.tab = Tab::Remap;
        app.advanced = true;
        app.pages.remap.fixture();
        app.pages.remap.section = crate::remap_page::RemapSection::Function;
        app.pages.remap.keycode_query = "volume".to_string();
        paint(&mut app, |app, ui| app.remap_tab(ui));
        // O frame não muda o rascunho nem abre escrita.
        assert_eq!(app.pages.remap.keycode_query, "volume");
        assert!(app.pages.remap.last.is_none());
        assert!(app.confirm.is_none());
        assert_eq!(
            crate::keycode_picker::search("volume", None).len(),
            2,
            "a grade filtra Volume Up e Volume Down"
        );
    }

    #[test]
    fn the_magnetic_spreadsheet_paints_with_sort_and_csv() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages
            .magnetic
            .load_fixture(royuan_codec::magnetic::MagneticModel::HE65_V2);
        let sort = crate::magnetic_page::TableSort {
            field: royuan_codec::magnetic::MagneticField::Travel,
            ascending: false,
        };
        app.pages.magnetic.sort = Some(sort);
        app.pages.magnetic.csv_path = "magnetic-teste.csv".to_string();
        paint(&mut app, |app, ui| app.magnetic_editor(ui));
        assert_eq!(app.pages.magnetic.sort, Some(sort), "a ordenação persiste");
        assert_eq!(app.pages.magnetic.csv_path, "magnetic-teste.csv");
        assert!(app.pages.magnetic.reading.is_some());
    }

    #[test]
    fn the_mouse_diagram_and_the_press_wizard_paint_and_step() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::MouseDemo);
        app.tab = Tab::Mouse;
        app.advanced = true;
        paint(&mut app, |app, ui| app.mouse_tab(ui));
        let diagram = app.pages.mouse.diagram.as_ref().expect("diagrama montado");
        assert!(diagram.button_count() >= 3);
        assert!(diagram.buttons.contains(&MousePart::Left));
        assert!(diagram.buttons.contains(&MousePart::Right));

        // The popup paints with a run in progress; a press advances it.
        app.pages.mouse.wizard.begin();
        paint(&mut app, |app, ui| app.mouse_tab(ui));
        assert!(app.pages.mouse.wizard.open);
        let left = crate::rawinput::RawEvent {
            relative: false,
            code: 0x110,
            value: 1,
            label: None,
            layer: 1,
            at: "00:00:00.000".to_string(),
            at_ms: 1_000,
            synthetic: false,
        };
        assert!(app.pages.mouse.wizard.observe(&left));
        paint(&mut app, |app, ui| app.mouse_tab(ui));
        assert_eq!(app.pages.mouse.wizard.progress().0, 2);
        app.pages.mouse.wizard.cancel();
    }

    #[test]
    fn the_mouse_sensor_and_performance_panels_paint() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::MouseDemo);
        app.tab = Tab::Mouse;
        app.advanced = true;
        paint(&mut app, |app, ui| app.mouse_tab(ui));
        let view = app
            .pages
            .mouse
            .mouse_view
            .as_ref()
            .expect("fixture do mouse");
        assert_eq!(crate::mouse_page::declared_stage_count(view), Some(4));
        assert!(crate::mouse_page::stage_count_label(view).contains("4 de 8"));
    }

    #[test]
    fn the_calibration_popup_paints_and_closes() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Calibration;
        app.advanced = true;
        app.pages.calibration.fixture();
        app.pages.calibration.progress.start(
            crate::calibration_page::CalibrationKind::Min,
            crate::calibration_page::now_ms(),
        );
        paint(&mut app, |app, ui| app.calibration_tab(ui));
        assert!(app.pages.calibration.progress.is_open());
        app.pages
            .calibration
            .progress
            .finish("dois frames enviados");
        paint(&mut app, |app, ui| app.calibration_tab(ui));
        app.pages.calibration.progress.close();
        assert!(!app.pages.calibration.progress.is_open());
    }

    #[test]
    fn the_animation_card_takes_a_file_and_refuses_a_foreign_panel() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        let dir = std::env::temp_dir().join(format!("epomaker-gui-anim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let png = dir.join("panel-320x172.png");
        image::RgbImage::from_pixel(320, 172, image::Rgb([1, 2, 3]))
            .save(&png)
            .expect("PNG de teste");
        app.load_animation_file(png.to_str().expect("utf8"));
        let form = &app.pages.screen.screen_form.animation;
        assert_eq!(form.geometry, Some((320, 172)));
        let gif = form.gif.as_ref().expect("um quadro de arquivo");
        assert_eq!(gif.frames.len(), 1);
        assert_eq!(gif.frames[0].1, 100, "PNG vira um quadro de 100 ms");

        // Um GIF de 160×80 não é um painel publicado: a tela diz o motivo e
        // não lista nenhum quadro para enviar.
        let bad = dir.join("two-frames-160x80.gif");
        std::fs::write(
            &bad,
            include_bytes!("../../epomaker-backup/tests/data/two-frames-160x80.gif"),
        )
        .expect("GIF de teste");
        app.load_animation_file(bad.to_str().expect("utf8"));
        let form = &app.pages.screen.screen_form.animation;
        assert!(form.gif.is_none());
        assert!(
            form.error
                .as_deref()
                .unwrap_or_default()
                .contains("320x172"),
            "{:?}",
            form.error
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_slot_menu_paints_next_to_the_selector() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.preload_capture(0);
        app.select_slot(1);
        paint(&mut app, |app, ui| app.slot_editor(ui));
        // O menu não altera nada sem um clique: copiar/colar só pelo menu.
        assert_eq!(app.pages.keyboard.slot_clipboard, None);
        assert!(app.pages.keyboard.layer.is_some());
    }

    /// O seletor de keycodes grava pelo caminho existente: o valor escolhido
    /// vira o `after` de quatro bytes do plano de slot, e a confirmação é a
    /// mesma de sempre (dry-run por padrão).
    #[test]
    fn a_named_keycode_becomes_the_four_byte_slot_plan() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.preload_capture(0);
        app.select_slot(1);
        let fn_key = royuan_codec::keycodes::lookup("Fn").expect("Fn no catálogo");
        app.pages.keyboard.choice = UsageCode::Keycode(fn_key);
        app.open_confirm_for_slot();
        let confirmed = app.confirm.take().expect("o diálogo abriu");
        match confirmed.plan() {
            ConfirmAction::Slot(plan) => {
                assert_eq!(plan.after, [0x0A, 0x01, 0x00, 0x00]);
                assert_eq!(plan.slot, 1);
                assert!(plan.dry_run, "o fixture não escreve de verdade");
            }
            other => panic!("esperava um plano de slot, veio {other:?}"),
        }
    }

    #[test]
    fn a_landed_slot_write_publishes_one_counted_success() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 41,
            before: [0, 0, 0, 0],
            after: [0x04, 0, 0, 0],
            dry_run: false,
        };
        let outcome = frame::Outcome {
            verdict: Verdict::Landed,
            sent: 1,
            read_back: Some([0x04, 0, 0, 0]),
        };
        app.handle(Msg::Written(Ok((outcome, plan))));
        assert_eq!(app.status.len(), 1, "um plano, um aviso");
        let (ok, text) = app.status.last().expect("o aviso saiu");
        assert!(*ok, "{text}");
        assert!(text.contains("1 frame enviado"), "{text}");
        assert!(text.contains("leitura de volta confere"), "{text}");
    }

    #[test]
    fn a_diverged_read_back_is_a_failure_and_never_says_it_matched() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let plan = WritePlan {
            vendor_id: 0x3151,
            product_id: 0x5030,
            model: "EPOMAKER HE65 V2".to_string(),
            profile: 0,
            slot: 41,
            before: [0, 0, 0, 0],
            after: [0x04, 0, 0, 0],
            dry_run: false,
        };
        let outcome = frame::Outcome {
            verdict: Verdict::Mismatch(crate::writeflow::SlotMismatch {
                expected: [0x04, 0, 0, 0],
                got: [0x03, 0, 0, 0],
            }),
            sent: 1,
            read_back: Some([0x03, 0, 0, 0]),
        };
        app.handle(Msg::Written(Ok((outcome, plan))));
        let (ok, text) = app.status.last().expect("o aviso saiu");
        assert!(!ok, "divergência não é sucesso: {text}");
        assert!(text.contains("divergiu"), "{text}");
        assert!(text.contains("04 00 00 00"), "{text}");
        assert!(text.contains("03 00 00 00"), "{text}");
        assert!(
            text.contains(crate::notice::NoticeCode::ReadBack.code()),
            "{text}"
        );
        assert!(!text.contains("confere"), "{text}");
    }

    #[test]
    fn a_dry_run_plan_publishes_exactly_one_notice() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.execute_mouse_write(mouse_plan(true));
        assert_eq!(
            app.status.len(),
            1,
            "um plano executado, um aviso: {:?}",
            app.status
        );
        let (ok, text) = app.status.last().expect("o aviso saiu");
        assert!(*ok, "dry-run é seguro: {text}");
        assert!(text.contains("dry-run"), "{text}");
        assert!(text.contains("nada foi enviado"), "{text}");
    }

    #[test]
    fn a_refused_plan_carries_our_catalog_code_and_the_measured_reason() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.advanced = false;
        app.execute_mouse_write(mouse_plan(false));
        let (ok, text) = app.status.last().expect("o aviso saiu");
        assert!(!ok, "{text}");
        assert!(text.contains("recusado"), "{text}");
        assert!(text.contains("avançado"), "{text}");
        assert!(
            text.contains(crate::notice::NoticeCode::AdvancedOff.code()),
            "{text}"
        );
    }

    #[test]
    fn importing_a_foreign_file_paints_nothing_and_says_why() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let before = app.pages.screen.perkey.clone();
        app.pages.screen.perkey_import = "/nao/existe/arte.png".to_string();
        app.import_perkey_file();
        let (ok, text) = app
            .pages
            .screen
            .perkey_note
            .clone()
            .expect("uma linha de resultado");
        assert!(!ok, "arquivo inexistente é recusa: {text}");
        assert!(text.contains("import recusado"), "{text}");
        assert_eq!(app.pages.screen.perkey, before, "a prancheta não mudou");
        // Um formato fora da lista é recusado pelo nome, não pelo decoder.
        let path = std::env::var_os("TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("import-jpeg-{}.jpg", std::process::id()));
        std::fs::write(&path, [0xFFu8, 0xD8, 0xFF, 0xE0, 0x00]).expect("escreve");
        app.pages.screen.perkey_import = path.display().to_string();
        app.import_perkey_file();
        let (ok, text) = app.pages.screen.perkey_note.clone().expect("linha");
        assert!(!ok);
        assert!(text.contains("jpeg"), "{text}");
        assert!(text.contains("PNG, BMP ou GIF"), "{text}");
        assert_eq!(app.pages.screen.perkey, before);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_guard_refuses_an_advanced_key_and_restore_changes_only_the_draft() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &layout::real_read(),
        ));
        // Slot 7 guarda um DKS: [tag, camada, alvo, tempo].
        if let Some(layer) = app.pages.keyboard.layer.as_mut() {
            layer.slots[7] = KeySlot::decode([0x0B, 0x00, 0x04, 20]);
        }
        let slots = app
            .pages
            .keyboard
            .layer
            .as_ref()
            .map(|layer| layer.slots.clone());
        let refusal =
            crate::keyguard::guard(slots.as_deref(), 7, crate::keyguard::EditTarget::Travel)
                .expect_err("DKS recusa travel");
        assert!(refusal.message().contains("DKS"));
        assert_eq!(refusal.slot(), Some(7));
        // Restaurar entra como rascunho e mantém o cursor na tecla.
        assert!(app.restore_advanced_key(7));
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(layer.slots[7], crate::keyguard::restore_slot());
        assert!(layer.dirty(), "o restore é uma edição pendente");
        assert_eq!(app.pages.keyboard.selected_slot, Some(7));
        let (ok, text) = app.status.last().expect("aviso");
        assert!(*ok);
        assert!(text.contains("nada foi enviado"), "{text}");
        // Com a tecla restaurada, o curso volta a ser editável.
        let slots = Some(layer.slots.clone());
        assert!(
            crate::keyguard::guard(slots.as_deref(), 7, crate::keyguard::EditTarget::Travel)
                .is_ok()
        );
    }

    #[test]
    fn each_new_control_is_reached_from_its_page() {
        // O atalho qualitativo, o import da prancheta e a guarda têm de estar
        // ligados na tela, não só existir no módulo.
        assert!(include_str!("settings_page.rs").contains("qualitative::buttons"));
        assert!(include_str!("mouse_magnetic.rs").contains("qualitative::haptic_scale"));
        assert!(include_str!("calibration_page.rs").contains("qualitative::rt_stab_scale"));
        assert!(include_str!("screen_page.rs").contains("prancheta_import::load"));
        assert!(include_str!("magnetic_page.rs").contains("keyguard::guard"));
        assert!(include_str!("app.rs").contains("discovery::panel"));
        assert!(include_str!("keyboard.rs").contains("selection::keys_in_rect"));
        // The editor comfort is wired, not just implemented.
        let keyboard = include_str!("keyboard.rs");
        for needle in [
            "context_menu",
            "keyboard_canvas_command",
            "draw_knob_zones",
            "keycode_picker::fn_choice",
            "select_all_slots",
        ] {
            assert!(keyboard.contains(needle), "keyboard.rs não usa {needle}");
        }
    }

    /// A keyboard page with the embedded capture and two keys selected.
    fn keyboard_app() -> GuiApp {
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &crate::layout::real_read(),
        ));
        app.profile = 0;
        app
    }

    #[test]
    fn select_all_and_cancel_selection_work_on_the_loaded_layer() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = keyboard_app();
        assert_eq!(app.select_all_slots(), 128);
        assert_eq!(app.pages.keyboard.selection.primary(), Some(0));
        assert_eq!(app.pages.keyboard.selected_slot, Some(0));
        // The palette follows the cursor: slot 0 is Escape in the captured layer.
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(
            app.pages.keyboard.choice,
            crate::usage::UsageCode::from_slot(layer.slots[0])
                .unwrap_or(crate::usage::UsageCode::Transparent)
        );
        app.clear_selection();
        assert!(app.pages.keyboard.selection.is_empty());
        assert_eq!(app.pages.keyboard.selected_slot, None);
    }

    #[test]
    fn the_floating_key_menu_edits_the_group_as_a_draft_only() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = keyboard_app();
        let before = app
            .pages
            .keyboard
            .layer
            .as_ref()
            .expect("camada")
            .original
            .clone();
        app.pages.keyboard.selection.replace([7, 13]);
        app.pages.keyboard.choice = crate::usage::UsageCode::Hid(0x06);
        app.apply_key_menu(KeyMenu::ApplyHere(13));
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(layer.slots[7], KeySlot::Hid { usage: 0x06 });
        assert_eq!(layer.slots[13], KeySlot::Hid { usage: 0x06 });
        assert_eq!(layer.original, before, "a leitura original não muda");
        // Desabilitar lands on the same group; the original is untouched.
        app.apply_key_menu(KeyMenu::Disable(7));
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(layer.slots[7], KeySlot::None);
        assert_eq!(layer.slots[13], KeySlot::None);
        // Restaurar brings the read value back for the group.
        app.apply_key_menu(KeyMenu::Restore(7));
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(layer.slots[7], before[7]);
        assert_eq!(layer.slots[13], before[13]);
        // Paste uses the copied slot, never the board.
        app.pages.keyboard.slot_clipboard = Some(1);
        app.apply_key_menu(KeyMenu::Paste(13));
        let layer = app.pages.keyboard.layer.as_ref().expect("camada");
        assert_eq!(layer.slots[13], layer.original[1]);
        assert_eq!(
            app.confirm.is_none(),
            true,
            "nada abriu um diálogo de escrita"
        );
    }

    #[test]
    fn the_boards_own_fn_key_is_not_remappable_at_confirm_time() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = keyboard_app();
        let fn_slot = app.fn_slot().expect("o layout desenha a tecla Fn");
        app.pages.keyboard.selected_slot = Some(fn_slot);
        app.pages.keyboard.choice = crate::usage::UsageCode::Hid(0x05);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_none(), "a Fn da placa não vira plano");
        let (ok, text) = app.status.last().expect("aviso");
        assert!(!ok);
        assert!(text.contains("Fn"), "{text}");
        // A key that is not the Fn cap still opens the one confirmation.
        let other = if fn_slot == 7 { 13 } else { 7 };
        app.pages.keyboard.selected_slot = Some(other);
        app.open_confirm_for_slot();
        assert!(app.confirm.is_some());
    }

    #[test]
    fn the_named_schema_writes_as_one_setting_batch() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use crate::localschemas::SchemaDraft;
        use crate::settings_page::SettingsView;

        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Settings;
        let view = SettingsView::fixture();
        let mut schema = SchemaDraft::default();
        schema.profile = 3;
        schema.debounce = 10;
        schema.sleep = view.draft.sleep.clone();
        schema.auto_os = view.draft.auto_os;
        schema.kboption = view.draft.kboption.clone();
        schema.report_rate = None;
        app.pages.settings.settings_view = Some(view);
        app.apply_named_schema_to_board("Teste", &schema);
        let preview = app
            .pages
            .settings
            .preset_preview
            .as_ref()
            .expect("o batch simulado preencheu a prévia");
        assert_eq!(preview.len(), 2, "perfil e debounce, e só eles");
        assert!(
            preview.iter().all(|(plan, _)| plan.dry_run),
            "no demo nada sai: o batch é simulado"
        );
        let kinds: Vec<crate::settings::SettingKind> =
            preview.iter().map(|(plan, _)| plan.knob.kind()).collect();
        assert!(kinds.contains(&crate::settings::SettingKind::Profile));
        assert!(kinds.contains(&crate::settings::SettingKind::Debounce));

        // A schema identical to the read state mounts nothing.
        app.pages.settings.preset_preview = None;
        let mut same = schema.clone();
        same.profile = app
            .pages
            .settings
            .settings_view
            .as_ref()
            .expect("view")
            .draft
            .profile;
        same.debounce = app
            .pages
            .settings
            .settings_view
            .as_ref()
            .expect("view")
            .draft
            .debounce;
        app.apply_named_schema_to_board("Igual", &same);
        assert!(app.pages.settings.preset_preview.is_none());
        let (ok, text) = app.status.last().expect("aviso");
        assert!(*ok);
        assert!(text.contains("já é o estado lido"), "{text}");
    }

    #[test]
    fn the_macro_text_step_is_its_own_row_and_respects_the_budget() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Macro;
        app.load_sample();
        let before = app
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .expect("exemplo")
            .text
            .clone();
        app.pages
            .macro_page
            .macro_editor
            .as_mut()
            .expect("editor")
            .text_step = "Hi".to_string();
        app.insert_macro_text();
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        assert_ne!(editor.text, before, "o texto do macro mudou");
        assert_eq!(
            editor.text_steps.len(),
            1,
            "o passo aparece como linha própria"
        );
        assert!(editor.text_error.is_none());
        let draft = editor.draft.as_ref().expect("o texto continua válido");
        assert!(draft.budget.units > 0 && draft.budget.units <= 248);
        let text_with_step = editor.text.clone();

        // Four characters and a non-ASCII one are refused, and the text stays.
        app.pages
            .macro_page
            .macro_editor
            .as_mut()
            .expect("editor")
            .text_step = "abcd".to_string();
        app.insert_macro_text();
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        assert!(editor.text_error.is_some());
        assert_eq!(editor.text, text_with_step, "a recusa não toca o rascunho");
        app.pages
            .macro_page
            .macro_editor
            .as_mut()
            .expect("editor")
            .text_step = "ç".to_string();
        app.insert_macro_text();
        assert!(app
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .expect("editor")
            .text_error
            .as_deref()
            .is_some_and(|text| text.contains("ç")));

        // Ctrl+Z/Ctrl+Y of the macro editor walk the inserted text steps.
        app.pages
            .macro_page
            .macro_editor
            .as_mut()
            .expect("editor")
            .text_step = "Hi".to_string();
        app.insert_macro_text();
        let with_two = app
            .pages
            .macro_page
            .macro_editor
            .as_ref()
            .expect("editor")
            .text_steps
            .len();
        assert_eq!(with_two, 2);
        app.undo_macro_step().expect("há passo de texto");
        let editor = app.pages.macro_page.macro_editor.as_ref().expect("editor");
        assert_eq!(editor.text_steps.len(), 1);
        assert!(editor.text_error.is_none());
        assert!(editor.draft.is_some());
        app.redo_macro_step().expect("refaz o passo");
        assert_eq!(
            app.pages
                .macro_page
                .macro_editor
                .as_ref()
                .expect("editor")
                .text_steps
                .len(),
            2
        );
        assert!(app.undo_macro_step().is_some());
        assert!(app.undo_macro_step().is_some());
        assert!(app.undo_macro_step().is_none(), "a pilha acabou");
    }

    #[test]
    fn the_keyboard_and_macro_tabs_paint_with_the_new_controls() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // The menus, the knob zones and the undo strip are drawn by these two
        // pages; painting them headless catches a panic a click test would.
        let mut app = keyboard_app();
        paint(&mut app, |app, ui| app.keymap_page(ui));
        app.pages.keyboard.selected_slot = Some(7);
        paint(&mut app, |app, ui| app.slot_editor(ui));

        let mut macro_app = GuiApp::new_inner(Theme::official(), vec![]);
        macro_app.selection = Some(Selection::Demo);
        macro_app.load_sample();
        paint(&mut macro_app, |app, ui| app.macro_tab(ui));
    }

    #[test]
    fn the_discovery_panel_tracks_the_job_with_its_own_phase() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use crate::discovery::DiscoveryPhase;
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        assert_eq!(app.discovery_phase, DiscoveryPhase::Ready { boards: 0 });
        app.handle(Msg::Boards(Err("hidraw negado".to_string())));
        assert_eq!(
            app.discovery_phase,
            DiscoveryPhase::Failed {
                reason: "hidraw negado".to_string()
            }
        );
        assert!(app.discovery_phase.covers_list());
        app.handle(Msg::Boards(Ok(vec![])));
        assert_eq!(app.discovery_phase, DiscoveryPhase::Ready { boards: 0 });
        assert!(!app.discovery_phase.covers_list());
    }

    #[test]
    fn the_discovery_window_paints_connecting_loaded_and_failed() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use crate::discovery::DiscoveryPhase;
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.discovery_open = true;
        for phase in [
            DiscoveryPhase::Scanning,
            DiscoveryPhase::Failed {
                reason: "permissão negada em /dev/hidraw0".to_string(),
            },
            DiscoveryPhase::Ready { boards: 0 },
            DiscoveryPhase::Ready { boards: 1 },
        ] {
            app.discovery_phase = phase;
            app.boards.clear();
            paint(&mut app, |app, ui| app.discovery_window(ui.ctx()));
        }
    }

    #[test]
    fn the_light_tabs_paint_with_power_save_locking_the_writes() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use crate::light_page::{LightTab, PowerSaveReading};
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.tab = Tab::Light;
        app.pages.light.power_save = Some(PowerSaveReading {
            family: royuan_codec::Family::Yc500,
            power_save: true,
            base: None,
            read_only: false,
            opcode: 0x86,
        });
        app.pages.light.tab = LightTab::Light;
        paint(&mut app, |app, ui| app.show_light(ui));
        app.pages.light.tab = LightTab::Edit;
        paint(&mut app, |app, ui| app.show_light(ui));
    }

    #[test]
    fn both_test_pages_paint_the_simulation_rows_and_the_absent_sound() {
        let _locale_guard = crate::i18n::locale_test_lock();
        use crate::clicksound::ClickSound;
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.pages.keytest.page.simulate = true;
        app.pages.keytest.page.sound = ClickSound::with_player(None, true);
        app.pages.mousetest.page.simulate = true;
        app.pages.mousetest.page.sound = ClickSound::with_player(None, true);
        crate::simulation::inject(&mut app.pages.keytest.page.panel);
        crate::simulation::inject(&mut app.pages.mousetest.page.panel);
        paint(&mut app, |app, ui| app.show_keytest(ui));
        paint(&mut app, |app, ui| app.show_mousetest(ui));
        // The absent reason is what the page shows, not a silent no-op.
        assert!(app
            .pages
            .keytest
            .page
            .sound
            .unavailable_reason()
            .unwrap()
            .contains("nenhum reprodutor"));
    }

    #[test]
    fn welcome_is_the_first_screen_and_picking_lands_on_the_keyboard() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.boards = vec![crate::app::demo_board()];
        app.open_welcome();
        assert!(app.welcome_open, "a busca é a primeira tela");
        assert!(app.job.is_none(), "abrir a tela não inicia transporte");
        paint(&mut app, |app, ui| app.welcome_screen(ui));
        assert!(app.welcome_open, "pintar não escolhe sozinho");

        app.welcome_pick(0);
        assert!(!app.welcome_open, "escolher fecha a busca");
        assert_eq!(app.tab, Tab::Keymap, "escolher leva à aba Teclado");
        assert_eq!(app.selection, Some(Selection::Device(0)));
        assert!(app.job.is_none(), "escolher não abre transporte");
        assert!(app
            .status
            .last()
            .map(|(_, text)| text.contains("aba Teclado") && text.contains("nenhuma página lida"))
            .unwrap_or(false));
    }

    #[test]
    fn closing_with_a_dirty_draft_asks_before_discarding() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let bytes = layout::real_read();
        let mut layer = LayerView::from_bytes(Source::Capture, 0, &bytes);
        layer.slots[0] = KeySlot::Hid { usage: 0x04 };
        app.pages.keyboard.layer = Some(layer);
        assert!(app.has_pending_draft());

        assert_eq!(app.request_close(), CloseOutcome::ConfirmDiscard);
        assert!(app.exit_confirm, "o diálogo de saída abriu");

        app.keep_editing();
        assert!(!app.exit_confirm);
        assert_eq!(app.request_close(), CloseOutcome::ConfirmDiscard);

        app.discard_and_exit();
        assert!(!app.exit_confirm);
        assert_eq!(
            app.request_close(),
            CloseOutcome::CloseNow,
            "depois de descartar, fechar passa direto"
        );
    }

    #[test]
    fn closing_without_a_draft_closes_directly() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        assert!(!app.has_pending_draft());
        assert_eq!(app.request_close(), CloseOutcome::CloseNow);
        assert!(!app.exit_confirm, "sem rascunho não há diálogo");
    }

    /// O menu "Mais" só sinaliza: o shell aplica o pedido na aba certa, e
    /// importar/exportar nunca chega armando o salvar global.
    #[test]
    fn the_more_menu_routes_each_action_without_moving_the_sidebar() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.open_welcome();
        app.apply_more_signals(MenuSignals {
            global_save: true,
            ..Default::default()
        });
        assert_eq!(app.tab, Tab::LocalSettings);
        assert!(!app.welcome_open, "o menu é uma saída explícita da busca");
        assert!(
            app.pages.localsettings.focus_global_save,
            "salvar global chega com o cartão apontado"
        );

        app.pages.localsettings.focus_global_save = true;
        app.apply_more_signals(MenuSignals {
            import_export: true,
            ..Default::default()
        });
        assert_eq!(app.tab, Tab::LocalSettings);
        assert!(
            !app.pages.localsettings.focus_global_save,
            "importar/exportar não arma o cartão de gravação"
        );

        app.apply_more_signals(MenuSignals {
            discovery: true,
            ..Default::default()
        });
        assert!(
            app.discovery_open,
            "descoberta HID abre o painel que já existe"
        );

        app.apply_more_signals(MenuSignals {
            about: true,
            ..Default::default()
        });
        assert_eq!(app.tab, Tab::About);

        app.apply_more_signals(MenuSignals {
            factory_reset: true,
            ..Default::default()
        });
        assert!(app.factory_reset_open, "a recusa do reset aparece em tela");
        assert_eq!(app.tab, Tab::About, "abrir a recusa não troca de aba");
    }

    /// "Sair" fecha de verdade e não passa pelo "minimizar ao fechar"; com
    /// rascunho, o diálogo de saída continua sendo o primeiro a responder.
    #[test]
    fn quit_from_the_menu_closes_and_a_draft_still_asks() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.system.minimize_on_close = true;
        app.apply_more_signals(MenuSignals {
            quit: true,
            ..Default::default()
        });
        assert!(app.exit_confirmed, "sem rascunho, sair encerra");
        assert_eq!(app.close_action(), CloseAction::Close, "sair não minimiza");

        let mut app = GuiApp::for_test();
        app.system.minimize_on_close = true;
        let bytes = layout::real_read();
        let mut layer = LayerView::from_bytes(Source::Capture, 0, &bytes);
        layer.slots[0] = KeySlot::Hid { usage: 0x04 };
        app.pages.keyboard.layer = Some(layer);
        app.apply_more_signals(MenuSignals {
            quit: true,
            ..Default::default()
        });
        assert!(app.exit_confirm, "o rascunho abre o diálogo de saída");
        assert!(!app.exit_confirmed, "nada é descartado sem a resposta");
        assert_eq!(app.close_action(), CloseAction::AskDraft);
    }

    /// "Minimizar ao fechar" esconde a janela, mas nunca às custas de um
    /// rascunho: o diálogo vem antes, e "Descartar e sair" fecha de verdade.
    #[test]
    fn minimize_on_close_hides_the_window_but_a_draft_still_asks() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.system.minimize_on_close = true;
        assert_eq!(app.close_action(), CloseAction::Minimize);
        assert!(!app.exit_confirm);

        let bytes = layout::real_read();
        let mut layer = LayerView::from_bytes(Source::Capture, 0, &bytes);
        layer.slots[0] = KeySlot::Hid { usage: 0x04 };
        app.pages.keyboard.layer = Some(layer);
        assert_eq!(app.close_action(), CloseAction::AskDraft);
        assert!(app.exit_confirm, "o diálogo abriu em vez de esconder");

        app.discard_and_exit();
        assert_eq!(app.close_action(), CloseAction::Close);
    }

    /// A janela de teste nasce inerte: nenhum switch ligado, nenhum caminho de
    /// `$HOME` e nenhum `notify-send` — um teste não dispara aviso do desktop.
    #[test]
    fn the_test_window_has_no_system_side_effects() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let app = GuiApp::for_test();
        assert!(!app.system.minimize_on_close);
        assert!(!app.system.autostart);
        assert!(!app.system.notifications);
        assert!(!app.system.notifications_available());
        assert!(app.system.path.as_os_str().is_empty());
        assert!(app.system.autostart_path.is_none());
    }

    /// A integração com a sessão desenha no Sobre e o menu "Mais" desenha na
    /// barra; nenhum dos dois abre HID, e o cartão do salvar global devolve a
    /// faixa ao abrir pelo menu.
    #[test]
    fn the_system_card_and_the_more_menu_paint_without_touching_the_board() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.tab = Tab::About;
        paint(&mut app, |app, ui| app.about_tab(ui));
        assert!(!app.factory_reset_open, "pintar o Sobre não abre a recusa");

        paint(&mut app, |app, ui| {
            let signals = crate::sysmenu::draw(ui, &app.theme, &mut app.system, &mut app.debug);
            assert_eq!(signals, MenuSignals::default(), "sem clique, sem pedido");
        });

        app.pages.localsettings.focus_global_save = true;
        app.tab = Tab::LocalSettings;
        paint(&mut app, |app, ui| app.localsettings_tab(ui));
        assert!(
            !app.pages.localsettings.focus_global_save,
            "a faixa do menu é consumida no primeiro quadro"
        );
        assert!(
            app.pages.localsettings.global_arm.is_none(),
            "nada foi armado"
        );
    }

    #[test]
    fn the_about_page_reads_vid_pid_from_the_selected_pair() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        // O teste roda na captura embutida: o par é o que a sidebar mostra.
        assert_eq!(app.selected_vid_pid(), Some((0x3151, 0x5030)));
        let board = app.board().expect("captura selecionada");
        assert_eq!(board.usb(), "3151:5030");
        // Sem seleção não há par: o Sobre mostra "—", nunca um par de catálogo.
        app.selection = None;
        assert_eq!(app.selected_vid_pid(), None);
    }

    #[test]
    fn the_error_panel_holds_the_last_failure_and_a_success_clears_it() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        assert!(app.error_overlay.is_none());
        app.note(false, "gravação recusada: ligue o switch avançado");
        assert_eq!(
            app.error_overlay.as_deref(),
            Some("gravação recusada: ligue o switch avançado")
        );
        // O mesmo texto vai para a barra, sem inventar segundo aviso.
        assert_eq!(app.status.last().map(|(ok, _)| *ok), Some(false));
        app.note(true, "leitura concluída");
        assert!(
            app.error_overlay.is_none(),
            "sucesso fecha o painel de erro"
        );
    }

    #[test]
    fn the_wait_panel_takes_its_area_from_the_open_tab() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        for (tab, domain) in [
            (Tab::Keymap, crate::notice::Domain::Keymap),
            (Tab::Mouse, crate::notice::Domain::Mouse),
            (Tab::Screen, crate::notice::Domain::Screen),
            (Tab::Backup, crate::notice::Domain::Backup),
        ] {
            app.tab = tab;
            assert_eq!(app.wait_domain(), domain, "{tab:?}");
        }
    }

    #[test]
    fn the_screen_send_section_names_the_rate_toggle_preview_and_clock() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::new_inner(Theme::official(), vec![]);
        app.selection = Some(Selection::ScreenDemo);
        app.tab = Tab::Screen;
        app.advanced = true;
        assert!(!app.pages.screen.show_frame_rate, "a taxa começa oculta");
        paint(&mut app, |app, ui| app.screen_tab(ui));
        assert!(app.pages.screen.show_frame_rate == false);
        let total = app.pages.screen.perkey.len();
        let caption = crate::screen_page::frame_preview_caption(0, total);
        assert!(caption.contains("prévia do quadro atual"));
        assert!(crate::screen_page::SYNC_SECTION_NAME.contains("0x28"));
        assert!(crate::screen_page::rate_hidden_line().contains("oculta"));
        app.pages.screen.show_frame_rate = true;
        paint(&mut app, |app, ui| app.screen_tab(ui));
        assert!(crate::screen_page::rate_line(40).contains("25.0 fps"));
    }

    #[test]
    fn the_window_size_dialog_has_the_two_vendor_exits() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        let small = Vec2::new(1000.0, 600.0);
        assert!(window_warning(small).is_some());
        assert!(window_size_check(small).is_err());
        app.window_size_action(WindowSizeChoice::CheckWindow, small);
        assert!(
            !app.window_size_ack,
            "Check Window com a janela pequena não fecha"
        );
        assert!(app
            .window_size_check
            .as_deref()
            .unwrap()
            .contains("Check Window"));

        app.window_size_action(WindowSizeChoice::CheckWindow, Vec2::new(1366.0, 768.0));
        assert!(
            app.window_size_ack,
            "depois de aumentar, Check Window fecha"
        );
        assert!(app.window_size_check.is_none());

        let mut app = GuiApp::for_test();
        app.window_size_action(WindowSizeChoice::StillContinue, small);
        assert!(app.window_size_ack, "Still continue aceita e fecha");
        assert_eq!(WindowSizeChoice::CheckWindow.label(), "Check Window");
        assert_eq!(WindowSizeChoice::StillContinue.label(), "Still continue");
    }

    #[test]
    fn the_custom_layer_read_declares_it_is_the_keymap_block() {
        let mut read = crate::keyboard::CustomLayerRead::default();
        assert!(read.line().contains("só o bloco do keymap"));
        assert!(read.line().contains("128 slots"));
        read.attempted = true;
        read.source = Some(Source::Device);
        let line = read.line();
        assert!(!line.contains("falhou"));
        assert!(line.contains("camada Custom"));
        read.source = None;
        read.reason = Some("HID fechou".to_string());
        assert!(read.line().contains("HID fechou"));
    }

    #[test]
    fn a_switch_type_can_be_assigned_to_one_key_without_touching_the_board() {
        let mut page = crate::keyboard::KeyboardPage::default();
        page.assign_switch(
            7,
            crate::switch_type::SwitchKind::Magnetic,
            Some("磁玉".to_string()),
        );
        assert_eq!(
            page.switch_for_slot(7, Some(crate::switch_type::SwitchKind::Mechanical)),
            Some(crate::switch_type::SwitchKind::Magnetic)
        );
        assert_eq!(
            page.switch_for_slot(13, Some(crate::switch_type::SwitchKind::Mechanical)),
            Some(crate::switch_type::SwitchKind::Mechanical)
        );
        assert_eq!(
            page.per_key_switch_name.get(&7).map(String::as_str),
            Some("磁玉")
        );
        page.clear_switch(7);
        assert_eq!(page.switch_for_slot(7, None), None);
    }

    #[test]
    fn the_cap_reads_travel_and_rt_from_the_magnetic_reading() {
        let mut page = crate::keyboard::KeyboardPage::default();
        let reading = crate::magnetic_page::MagneticReading::fixture(
            royuan_codec::magnetic::MagneticModel::HE65_V2,
        );
        let (travel, rt) = page.travel_rt_for(Some(&reading), 7);
        assert!(travel.is_some());
        assert!(rt.is_some());
        page.show_cap_numbers = false;
        assert_eq!(page.travel_rt_for(Some(&reading), 7), (None, None));
        assert_eq!(page.travel_rt_for(None, 7), (None, None));
    }

    #[test]
    fn the_magnetic_tab_carries_travel_and_the_scheme_library_paints_without_a_backend() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.pages
            .magnetic
            .load_fixture(royuan_codec::magnetic::MagneticModel::HE65_V2);
        // Travel is inside Chaves Magnéticas now: the tab paints, and asking the
        // field for Travel is still honoured by the same page.
        app.pages.keyboard.editor_tab = EditorTab::Magnetic;
        app.pages.magnetic.field = Some(royuan_codec::magnetic::MagneticField::Travel);
        paint(&mut app, |app, ui| app.editor_tabs(ui, 420.0));
        assert_eq!(
            app.pages.magnetic.field,
            Some(royuan_codec::magnetic::MagneticField::Travel),
            "o campo travel vive dentro da aba de chaves magnéticas"
        );

        app.pages.keyboard.editor_tab = EditorTab::Custom;
        app.pages.keyboard.custom_sub = CustomSub::KeyScheme;
        paint(&mut app, |app, ui| app.editor_tabs(ui, 420.0));
        assert!(app.pages.keyboard.schemes_loaded);
    }

    #[test]
    fn the_fn_scheme_card_and_the_window_dialog_paint_without_a_backend() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = GuiApp::for_test();
        app.advanced = true;
        app.pages.fn_page.fn_layer = Some(crate::fn_page::FnLayerView {
            image: vec![0u8; crate::fn_page::FN_IMAGE_BYTES],
            echoed_pages: 0,
            pages: 8,
            profile: 0,
            os: Os::Win,
            fixture: true,
        });
        paint(&mut app, |app, ui| app.fn_tab(ui));
        assert!(
            app.pages.fn_page.schemes_loaded,
            "a biblioteca Fn carrega ao abrir"
        );

        paint(&mut app, |app, ui| {
            let ctx = ui.ctx().clone();
            app.window_size_dialog(&ctx);
        });
    }

    #[test]
    fn the_rail_list_never_reaches_the_device_card() {
        // 1440x960 and 1280x720 are the two acceptance windows; the smaller
        // ones only have to scroll, never overlap.
        for height in [960.0, 900.0, 720.0, 680.0, 1440.0] {
            let rail = crate::app::rail_layout(height);
            assert!(
                rail.nav.bottom() <= rail.card.top() + 0.01,
                "{height}: lista termina em {:.1}, cartão começa em {:.1}",
                rail.nav.bottom(),
                rail.card.top()
            );
            assert!(rail.nav.height() >= 0.0, "{height}: altura negativa");
            assert_eq!(rail.card.height(), crate::app::DEVICE_CARD_HEIGHT);
            // Every one of the 15 rows is reachable: it fits, or the list
            // scrolls inside its own strip.
            let content = Tab::NAV.len() as f32 * crate::widgets::NAV_ITEM_HEIGHT;
            assert!(
                content <= rail.nav.height() + 0.5 || rail.scrolls,
                "{height}: {content:.0} px de abas em {:.0} px de área",
                rail.nav.height()
            );
        }
        assert!(
            !crate::app::rail_layout(960.0).scrolls,
            "as 15 abas cabem em 960 px sem rolagem"
        );
        assert!(
            crate::app::rail_layout(720.0).scrolls,
            "em 720 px a lista rola em vez de passar por baixo do cartão"
        );
    }

    #[test]
    fn no_nav_row_or_card_text_is_wider_than_the_rail() {
        let theme = Theme::official();
        let usable = crate::app::NAV_WIDTH - 8.0; // scrollbar + breathing room
        for tab in Tab::NAV {
            let width = 46.0 + crate::widgets::estimate_width(tab.label(), theme.type_scale.button);
            assert!(
                width <= usable,
                "{} precisa de {width:.1} px, o painel tem {usable:.1}",
                tab.label()
            );
        }
        // The card lives inside 20 px panel margins and 12 px of its own. What
        // it prints is the icon, the model name and one state line — the wide
        // HID button and the format badge are gone, as in the original card.
        let card_inner = crate::app::NAV_WIDTH - 40.0 - 24.0 - 24.0;
        for text in ["HE65 V2", "selecionado (HID)", "conectado"] {
            assert!(
                crate::widgets::estimate_width(text, theme.type_scale.small) <= card_inner,
                "{text} estoura {card_inner:.1} px"
            );
        }
        let source = include_str!("app.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or("");
        assert!(
            !source.contains("Dispositivos HID ("),
            "o botão largo saiu do cartão"
        );
    }

    #[test]
    fn the_diagnostic_gate_empties_every_declared_surface() {
        let _locale_guard = crate::i18n::locale_test_lock();
        // Gate off: the registry returns nothing, and the shell strings that
        // carry the diagnostics are blank too.
        assert!(crate::debug::visible_surfaces(false).is_empty());
        let mut app = GuiApp::for_test();
        app.debug = false;
        assert!(
            app.page_meta().2.is_empty(),
            "subtítulo de protocolo com a flag desligada: {:?}",
            app.page_meta().2
        );
        assert_eq!(
            display_board_name("EPOMAKER HE65 V2 — captura real", false),
            "HE65 V2"
        );
        // Gate on: the same surfaces come back exactly as before.
        let on = crate::debug::visible_surfaces(true);
        assert_eq!(on.len(), crate::debug::SURFACES.len());
        app.debug = true;
        assert!(!app.page_meta().2.is_empty());
        assert!(app.page_meta().2.contains("65%"));
        assert_eq!(
            display_board_name("EPOMAKER HE65 V2 — captura real", true),
            "HE65 V2 — captura real"
        );
    }

    /// Every string the painted frame carries: labels, card titles, captions.
    /// A hover tooltip is not drawn until hover, so it never lands here.
    fn painted_texts(ctx: &egui::Context, build: &mut dyn FnMut(&mut egui::Ui)) -> Vec<String> {
        let mut out = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            egui::CentralPanel::default().show(ctx, |ui| build(ui));
            let output = ctx.end_pass();
            out.clear();
            for clipped in &output.shapes {
                collect_shape_text(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn collect_shape_text(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_shape_text(shape, out);
                }
            }
            _ => {}
        }
    }

    fn page_id(tab: Tab) -> &'static str {
        match tab {
            Tab::Light => "iluminacao",
            Tab::Screen => "tela",
            Tab::Calibration => "calibracao",
            Tab::Remap => "remapeamento",
            Tab::Recoil => "recuo",
            Tab::Fn => "fn",
            Tab::Macro => "macro",
            Tab::Backup => "backup",
            Tab::LocalSettings => "local",
            Tab::About => "sobre",
            _ => "outra",
        }
    }

    fn draw_page(app: &mut GuiApp, tab: Tab, ui: &mut egui::Ui) {
        app.tab = tab;
        match tab {
            // Iluminação has three sub-tabs; all three are painted so a legend
            // that lives in Light Edit is swept too.
            Tab::Light => {
                for sub in crate::light_page::LightTab::ALL {
                    app.pages.light.tab = sub;
                    app.show_light(ui);
                }
            }
            Tab::Screen => app.show_screen(ui),
            Tab::Calibration => app.show_calibration(ui),
            Tab::Remap => app.show_remap(ui),
            Tab::Recoil => app.show_recoil(ui),
            Tab::Fn => app.show_fn_page(ui),
            Tab::Backup => app.show_backup(ui),
            Tab::LocalSettings => app.show_localsettings(ui),
            Tab::About => app.show_about(ui),
            Tab::Keymap => app.show_keyboard(ui),
            Tab::Mouse => app.show_mouse(ui),
            Tab::KeyTest => app.show_keytest(ui),
            Tab::MouseTest => app.show_mousetest(ui),
            Tab::Macro => app.show_macro_page(ui),
            Tab::Settings => app.show_settings(ui),
        }
    }

    fn page_app(tab: Tab) -> GuiApp {
        let mut app = GuiApp::for_test();
        app.selection = Some(match tab {
            Tab::Light | Tab::Calibration | Tab::Fn => Selection::Demo,
            Tab::Screen => Selection::ScreenDemo,
            Tab::Remap | Tab::Recoil => Selection::MouseDemo,
            _ => Selection::Demo,
        });
        app.advanced = true;
        app
    }

    /// Every literal that betrays the implementation: capture markers, the
    /// vendor class flags, opcode names, wire hex, keymap "slot" vocabulary and
    /// the vendor API spellings. With the gate off none of them may reach a
    /// painted frame, on any page or in the confirmation dialog.
    const IMPLEMENTATION_LITERALS: &[&str] = &[
        "captura real",
        "isSupportOLED",
        "noDefaultKeycode",
        "keycode:",
        "slot ",
        "SET_",
        "GET_",
        "0x",
        "other.",
        "defaultDPI",
        "dpiStepRanges",
        "sleepTimers",
        "mouseLayout",
        "angleTune",
        "targetKeyTypes",
        "switchTypes",
        "bundle.pretty.js",
        "screen-sync",
        "macro_edit",
    ];

    fn assert_no_implementation_literal(page: &str, texts: &[String]) {
        for text in texts {
            for literal in IMPLEMENTATION_LITERALS {
                assert!(
                    !text.contains(literal),
                    "{page}: \"{literal}\" ainda aparece com a flag desligada em {text:?}"
                );
            }
        }
    }

    /// A window the vendor app is designed for: `1440×960`. The keymap page has
    /// to land inside it — the whole character grid, and every rail control —
    /// with no page scrollbar. The chrome is the real one (top bar, 30 px status
    /// bar, 16 px side gutters), so the numbers are the window's.
    fn paint_keymap_at(window: egui::Vec2) -> KeyboardPage {
        let mut app = GuiApp::for_test();
        app.selection = Some(Selection::Demo);
        app.tab = Tab::Keymap;
        app.pages.keyboard.layer = Some(LayerView::from_bytes(
            Source::Capture,
            0,
            &crate::layout::real_read(),
        ));
        app.select_slot(41);
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window));
        for _ in 0..3 {
            ctx.begin_pass(input.clone());
            egui::TopBottomPanel::top("teste-topo")
                .exact_height(46.0)
                .show(&ctx, |_ui| {});
            egui::TopBottomPanel::bottom("teste-rodape")
                .exact_height(30.0)
                .show(&ctx, |_ui| {});
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 8,
                }))
                .show(&ctx, |ui| app.show_keyboard(ui));
            let _ = ctx.end_pass();
        }
        app.pages.keyboard
    }

    #[test]
    fn the_keymap_page_fits_a_1440_by_960_window() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let page = paint_keymap_at(egui::vec2(1440.0, 960.0));
        let fit = page.layout_fit;
        assert!(
            fit.page_overflow <= 0.5,
            "a página passa {:.1} px do rodapé: {fit:?}",
            fit.page_overflow
        );
        assert!(
            fit.rail_bottom <= fit.rail_limit + 0.5,
            "o último controle do rail termina em {:.1} e a área acaba em {:.1}",
            fit.rail_bottom,
            fit.rail_limit
        );
        // Six columns of the catalog, eight rows, all of them sized to fit.
        assert_eq!(fit.grid_rows, 8, "{fit:?}");
        assert!(
            fit.grid_cell >= 20.0,
            "a grade encolheu até {:.1} px por célula: ilegível",
            fit.grid_cell
        );
    }

    /// Every text the frame paints, with the rectangle it lands in.
    fn painted_text_rects(ctx: &egui::Context, build: &mut dyn FnMut(&mut egui::Ui)) -> Vec<(String, egui::Rect)> {
        let mut out = Vec::new();
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            egui::CentralPanel::default().show(ctx, |ui| build(ui));
            let output = ctx.end_pass();
            out.clear();
            for clipped in &output.shapes {
                collect_shape_text_rect(&clipped.shape, &mut out);
            }
        }
        out
    }

    fn collect_shape_text_rect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(text) => {
                let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                out.push((text.galley.text().to_string(), rect));
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_shape_text_rect(shape, out);
                }
            }
            _ => {}
        }
    }

    /// The Iluminação header used to be painted under the sub-tab strip: the
    /// sub-tabs ("Light / Light Edit / My Works") started at the top of the
    /// panel instead of below the title, and "Iluminação" came out overlapped
    /// by "Light". The two rects may not touch.
    #[test]
    fn the_light_header_is_not_painted_over_its_tab_strip() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let mut app = page_app(Tab::Light);
        app.tab = Tab::Light;
        let ctx = egui::Context::default();
        app.theme.install(&ctx);
        let title = app.page_meta().1;
        assert_eq!(title, "Iluminação");
        let texts = painted_text_rects(&ctx, &mut |ui| {
            app.content_header(ui);
            ui.add_space(app.theme.spacing.md);
            app.show_light(ui);
        });
        let title_rect = texts
            .iter()
            .find(|(text, _)| text == &title)
            .map(|(_, rect)| *rect)
            .expect("o título da página não foi desenhado");
        // The sub-tab strip's first label, painted by the lighting page itself.
        let tab_rect = texts
            .iter()
            .filter(|(text, _)| text == "Light")
            .map(|(_, rect)| *rect)
            .min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
            .expect("a sub-aba Light não foi desenhada");
        assert!(
            title_rect.bottom() <= tab_rect.top() + 0.5,
            "o título {title:?} termina em {:.1} e a sub-aba Light começa em {:.1}: um pinta por cima do outro",
            title_rect.bottom(),
            tab_rect.top()
        );
    }

    /// At 1024×680 the page is allowed to scroll again (there is no honest way
    /// to show everything), but the grid still never draws a cell smaller than
    /// its floor.
    #[test]
    fn the_short_window_keeps_the_cell_floor() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let page = paint_keymap_at(egui::vec2(1024.0, 680.0));
        let fit = page.layout_fit;
        assert!(
            fit.grid_cell >= crate::keyboard::CHAR_CELL_MIN,
            "{fit:?}"
        );
        assert_eq!(fit.grid_rows, 8, "{fit:?}");
    }

    /// The sweep the screenshot asked for: every tab painted with the gate off
    /// carries no implementation literal, and the Tela card for a board with no
    /// panel names the model in product language.
    #[test]
    fn no_implementation_literal_survives_the_gate_off() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        crate::debug::pin_for_test(false);

        for tab in Tab::NAV {
            let mut app = page_app(tab);
            // `for_test` publishes the off value, so the pin goes after it.
            crate::debug::pin_for_test(false);
            let texts = painted_texts(&ctx, &mut |ui| draw_page(&mut app, tab, ui));
            assert_no_implementation_literal(tab.label(), &texts);

            if tab == Tab::Screen {
                // The board the screenshot caught: the HE65 V2 has no panel, so
                // the tab draws the measured refusal instead of the editor.
                let mut app = page_app(tab);
                app.selection = Some(Selection::Demo);
                let texts = painted_texts(&ctx, &mut |ui| {
                    app.tab = tab;
                    app.show_screen(ui);
                });
                assert_no_implementation_literal("Tela (HE65)", &texts);
                assert!(
                    texts.iter().any(|text| text.contains("HE65 V2")),
                    "o cartão precisa nomear o modelo: {texts:?}"
                );
            }
        }

        let mut app = GuiApp::for_test();
        crate::debug::pin_for_test(false);
        app.confirm = Some(Confirmed::new(
            ConfirmAction::DemoCapture,
            confirm_view_demo_capture(),
        ));
        let texts = painted_texts(&ctx, &mut |ui| crate::confirm::show(&mut app, ui.ctx()));
        assert_no_implementation_literal("confirmar", &texts);

        crate::debug::unpin_for_test();
    }

    /// The other half of the gate: with it on, the Tela card and the capture
    /// dialog come back with the measured text, whole.
    #[test]
    fn the_screen_card_returns_the_measured_text_with_the_gate_on() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut app = GuiApp::for_test();
        // `for_test` publishes the off value, so the pin goes after it.
        crate::debug::pin_for_test(true);
        app.selection = Some(Selection::Demo);
        app.advanced = true;
        let texts = painted_texts(&ctx, &mut |ui| {
            app.tab = Tab::Screen;
            app.show_screen(ui);
        });
        for expected in [
            "EPOMAKER HE65 V2 — captura real",
            "3151:5030",
            "isSupportOLED=false",
            "só na CLI",
        ] {
            assert!(
                texts.iter().any(|text| text.contains(expected)),
                "com a flag ligada falta {expected:?}: {texts:?}"
            );
        }

        let mut app = GuiApp::for_test();
        crate::debug::pin_for_test(true);
        app.confirm = Some(Confirmed::new(
            ConfirmAction::DemoCapture,
            confirm_view_demo_capture(),
        ));
        let texts = painted_texts(&ctx, &mut |ui| crate::confirm::show(&mut app, ui.ctx()));
        assert!(
            texts.iter().any(|text| text.contains("captura real")),
            "o diálogo perdeu o texto medido: {texts:?}"
        );

        crate::debug::unpin_for_test();
    }

    /// The pure helpers behind the Tela card: the same strings without a paint.
    #[test]
    fn the_screen_card_helpers_keep_the_catalogue_text_only_with_the_gate_on() {
        let model = "EPOMAKER HE65 V2 — captura real";
        assert_eq!(crate::screen_page::card_model_line(model, false), "HE65 V2");
        assert_eq!(crate::screen_page::card_model_line(model, true), model);

        let catalogue = "o catálogo não declara tela para 3151:5030: a classe do HE65 V2/G84 \
                         HE publica isSupportOLED=false e a prosa não nomeia painel";
        let off = crate::screen_page::no_screen_reason(Some(catalogue), false);
        assert!(!off.contains("3151"), "{off}");
        assert!(!off.contains("isSupportOLED"), "{off}");
        assert_eq!(crate::screen_page::no_screen_reason(Some(catalogue), true), catalogue);

        let off = crate::screen_page::no_screen_paragraph(false);
        assert!(!off.contains("CLI"), "{off}");
        assert!(!off.contains("screen-sync"), "{off}");
        assert!(off.contains("nenhum botão aparece"), "{off}");
        let on = crate::screen_page::no_screen_paragraph(true);
        assert!(on.contains("só na CLI"), "{on}");
        assert!(on.contains("screen-sync"), "{on}");
    }

    /// The sweep: every page declares its protocol legends in
    /// `debug::PAGE_LEGENDS`. Painted with the gate off, none of them may reach
    /// the frame; painted with it on, each one must still be there — otherwise
    /// the declaration would be a no-op and the test would prove nothing.
    #[test]
    fn no_declared_protocol_legend_survives_the_gate_off() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let tabs = [
            Tab::Light,
            Tab::Screen,
            Tab::Calibration,
            Tab::Remap,
            Tab::Recoil,
            Tab::Fn,
            Tab::Macro,
            Tab::Backup,
            Tab::LocalSettings,
            Tab::About,
        ];
        for tab in tabs {
            let id = page_id(tab);
            let legends = crate::debug::legends_for(id);
            assert!(
                !legends.is_empty(),
                "a página {id} não declara nenhuma legenda de protocolo"
            );

            let mut app = rich_clean_app(tab);
            crate::debug::pin_for_test(false);
            let off = painted_texts(&ctx, &mut |ui| draw_page(&mut app, tab, ui));
            for legend in legends {
                assert!(
                    !off.iter().any(|text| text.contains(legend)),
                    "{id}: \"{legend}\" ainda aparece com a flag desligada"
                );
            }

            let mut app = rich_clean_app(tab);
            crate::debug::pin_for_test(true);
            let on = painted_texts(&ctx, &mut |ui| draw_page(&mut app, tab, ui));
            for legend in legends {
                assert!(
                    on.iter().any(|text| text.contains(legend)),
                    "{id}: \"{legend}\" não aparece nem com a flag ligada"
                );
            }
            crate::debug::unpin_for_test();
        }
    }

    /// The richest clean state a page can be painted in: the same fixtures the
    /// screenshot harness loads (macro sample, mouse fixture, settings fixture,
    /// a selected key with the custom editor open).
    fn rich_clean_app(tab: Tab) -> GuiApp {
        let mut app = page_app(tab);
        match tab {
            Tab::Macro => app.load_sample(),
            Tab::Mouse => {
                app.selection = Some(Selection::MouseDemo);
                app.ensure_mouse_view();
            }
            Tab::Settings => app.ensure_settings_view(),
            Tab::Keymap => {
                app.pages.keyboard.selected_slot = Some(41);
                app.pages.keyboard.editor_tab = EditorTab::Custom;
            }
            _ => {}
        }
        app
    }

    /// Every page painted with the gate off, keyed by the surface's name.
    fn painted_clean_surfaces(ctx: &egui::Context) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for tab in Tab::NAV {
            let mut app = rich_clean_app(tab);
            crate::debug::pin_for_test(false);
            let texts = painted_texts(ctx, &mut |ui| draw_page(&mut app, tab, ui));
            out.push((tab.label().to_string(), texts));
            if tab == Tab::Keymap {
                for editor in EditorTab::ALL {
                    if editor == EditorTab::Custom {
                        for sub in CustomSub::ALL {
                            let mut app = rich_clean_app(tab);
                            app.pages.keyboard.editor_tab = editor;
                            app.pages.keyboard.custom_sub = sub;
                            crate::debug::pin_for_test(false);
                            let texts = painted_texts(ctx, &mut |ui| draw_page(&mut app, tab, ui));
                            out.push((
                                format!("{} · {} · {}", tab.label(), editor.label(), sub.label()),
                                texts,
                            ));
                        }
                    } else {
                        let mut app = rich_clean_app(tab);
                        app.pages.keyboard.editor_tab = editor;
                        crate::debug::pin_for_test(false);
                        let texts = painted_texts(ctx, &mut |ui| draw_page(&mut app, tab, ui));
                        out.push((format!("{} · {}", tab.label(), editor.label()), texts));
                    }
                }
            }
        }
        crate::debug::unpin_for_test();
        out
    }

    fn is_hex_byte(token: &str) -> bool {
        token.len() == 2 && token.chars().all(|c| c.is_ascii_hexdigit())
    }

    /// The diagnostic patterns the clean UI must never paint. User-authored
    /// content (a macro name, a file name, a chosen colour) is not matched:
    /// the patterns are protocol shapes, not arbitrary text.
    fn diagnostic_marker(text: &str) -> Option<&'static str> {
        let lower = text.to_ascii_lowercase();
        if lower.contains("0x") {
            return Some("opcode 0x");
        }
        let tokens: Vec<&str> = lower
            .split_whitespace()
            .map(|token| token.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
            .filter(|token| !token.is_empty())
            .collect();
        for (index, token) in tokens.iter().enumerate() {
            if matches!(
                *token,
                "frame" | "frames" | "opcode" | "opcodes" | "get" | "get_all_buttons" | "bulk"
            ) || token.starts_with("set_")
                || token.starts_with("get_")
            {
                return Some("vocabulário de protocolo");
            }
            if matches!(*token, "gen2" | "yc500" | "sonix") {
                return Some("nome de família");
            }
            if *token == "byte" {
                if let Some(next) = tokens.get(index + 1) {
                    if next.starts_with(|c: char| c.is_ascii_digit()) {
                        return Some("byte + número");
                    }
                }
            }
            if *token == "slot" {
                if let Some(next) = tokens.get(index + 1) {
                    if is_hex_byte(next) {
                        return Some("slot em hex");
                    }
                }
            }
            if token.chars().all(|c| c.is_ascii_digit()) {
                if matches!(
                    tokens.get(index + 1).copied(),
                    Some("byte" | "bytes" | "byte." | "bytes.")
                ) {
                    return Some("contagem de bytes");
                }
            }
            if is_hex_byte(token) && token.chars().any(|c| c.is_ascii_digit()) && *token != "de" {
                let mut run = 1;
                let mut next = index + 1;
                let mut letter_only = !token.chars().any(|c| c.is_ascii_digit());
                while next < tokens.len() && is_hex_byte(tokens[next]) && tokens[next] != "de" {
                    run += 1;
                    letter_only |= !tokens[next].chars().any(|c| c.is_ascii_digit());
                    next += 1;
                }
                // Three tokens can be ordinary decimal text ("54 de 66");
                // a real hex dump is four long or carries a letter-only byte
                // like `bb`.
                if run >= 3 && (run >= 4 || letter_only) {
                    return Some("sequência hex");
                }
            }
        }
        const VENDOR: &[&str] = &[
            "issupportoled",
            "nodefaultkeycode",
            "sleeptimers",
            "dpistepranges",
            "mouselayout",
            "angletune",
            "targetkeytypes",
            "switchtypes",
            "bundle.pretty",
            "macro_edit",
            "buttonfunction",
            "keymapper",
            "macro_id_max",
            "royuan_codec",
            "ch585_codec",
            "sleeptime",
            "defaultdpi",
            "magneticparams",
            "topdeadzonetravel",
            "kb option",
        ];
        for vendor in VENDOR {
            if lower.contains(vendor) {
                return Some("nome de campo do fornecedor");
            }
        }
        None
    }

    /// Text the operator authored and the page echoes verbatim (a macro body,
    /// a scheme name, a chosen local path). The pattern never reproves those:
    /// a user is free to name a macro `gen2` or paste hex into the text.
    fn is_user_data(text: &str) -> bool {
        text.starts_with("macro(")
            || text.contains("name=\"")
            || text.starts_with('/')
            || text.starts_with('~')
    }

    /// The property: with the gate off, no page paints a diagnostic shape —
    /// hex bytes, `0x` opcodes, family slugs, vendor field names, byte counts
    /// or `slot NN`. Runs across every page with the fixture state the
    /// screenshots use, so a protocol block that only appears once an editor
    /// is open is swept too.
    #[test]
    fn clean_pages_paint_no_diagnostic_pattern() {
        let _locale_guard = crate::i18n::locale_test_lock();
        let ctx = egui::Context::default();
        let theme = Theme::official();
        theme.install(&ctx);
        let mut failures = Vec::new();
        for (surface, texts) in painted_clean_surfaces(&ctx) {
            for text in texts {
                if is_user_data(&text) {
                    continue;
                }
                if let Some(marker) = diagnostic_marker(&text) {
                    failures.push(format!("{surface}: {marker} em {text:?}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "diagnóstico vazou no modo limpo:\n{}",
            failures.join("\n")
        );
    }

    /// The pattern matcher itself: it catches the exact shapes the Macro tab
    /// leaked and ignores ordinary product text.
    #[test]
    fn the_diagnostic_pattern_catches_the_measured_leaks() {
        for leak in [
            "página 0: 0b 00 00 38 01 00 00 bb 01 00 e0 80 …",
            "slot 09  09 00 00 00",
            "Modo de reprodução (byte 1 do slot 0x09)",
            "frames de página (1 · header [0x0B, slot, page, 56, last, 0, 0, ck])",
            "eventos: pressionar C (mods 0x01)",
            "o save envia 56 bytes e confere relendo o slot",
            "a placa gen2 aceita",
            "macros são entradas de 256 bytes",
            "ButtonFunction::Macro grava 09 modo idLo idHi",
        ] {
            assert!(
                diagnostic_marker(leak).is_some(),
                "o padrão não pegou o vazamento medido: {leak:?}"
            );
        }
        for clean in [
            "A lista vem da placa; abrir um item mostra o texto no formato de edição",
            "o save grava o macro no slot e confere relendo",
            "Press to Play é o alias do modo press: o mesmo modo, não um modo separado",
            "54 de 66 teclas com LED medido",
            "#f24d4d · matiz 0 deg",
            "macro(0) name=\"Exemplo\": press(C, mods=lctrl) delay(40) release(C, mods=lctrl)",
        ] {
            assert_eq!(
                diagnostic_marker(clean),
                None,
                "falso positivo em texto de produto: {clean:?}"
            );
        }
        // User-authored text is exempt even when it looks like a protocol note.
        assert!(is_user_data("macro(0) name=\"gen2 0x0b\""));
        assert!(is_user_data("/home/ravi/backup/00ff.json"));
        assert!(!is_user_data("frames de página (1)"));
    }
}
