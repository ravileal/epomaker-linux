# Cobertura total

Documento gerado por `tools/merge-coverage.py` a partir dos oito JSONL de `re/analysis/coverage/`. Não editar à mão: qualquer número abaixo sai do registro consolidado `items.jsonl`.

## Números

- total de itens: **4000**

| status | itens |
|---|---:|
| COVERED | 2473 |
| PARTIAL | 480 |
| MISSING | 94 |
| OUT_OF_SCOPE | 953 |

Lacuna real (**MISSING + PARTIAL**): **574** itens (94 MISSING + 480 PARTIAL), **18.8%** do total sem os OUT_OF_SCOPE (574/3047).

## Por arquivo (8 camadas)

| arquivo | JSONL | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---|---:|---:|---:|---:|---:|
| ui-string | [ui-string.jsonl](../re/analysis/coverage/ui-string.jsonl) | 1589 | 695 | 177 | 81 | 636 |
| ui-component | [ui-component.jsonl](../re/analysis/coverage/ui-component.jsonl) | 599 | 367 | 17 | 1 | 214 |
| service | [service.jsonl](../re/analysis/coverage/service.jsonl) | 96 | 33 | 6 | 0 | 57 |
| format | [format.jsonl](../re/analysis/coverage/format.jsonl) | 63 | 26 | 14 | 1 | 22 |
| field | [field.jsonl](../re/analysis/coverage/field.jsonl) | 66 | 42 | 23 | 1 | 0 |
| wire | [wire.jsonl](../re/analysis/coverage/wire.jsonl) | 285 | 17 | 240 | 9 | 19 |
| route | [route.jsonl](../re/analysis/coverage/route.jsonl) | 19 | 10 | 3 | 1 | 5 |
| model | [model.jsonl](../re/analysis/coverage/model.jsonl) | 1283 | 1283 | 0 | 0 | 0 |

## Por camada declarada na linha

| camada | total | COVERED | PARTIAL | MISSING | OUT_OF_SCOPE |
|---|---:|---:|---:|---:|---:|
| default | 10 | 10 | 0 | 0 | 0 |
| field | 34 | 20 | 14 | 0 | 0 |
| format | 15 | 5 | 3 | 1 | 6 |
| iede | 9 | 0 | 1 | 0 | 8 |
| interaction | 15 | 12 | 3 | 0 | 0 |
| model | 1283 | 1283 | 0 | 0 | 0 |
| persist | 13 | 5 | 4 | 0 | 4 |
| route | 19 | 10 | 3 | 1 | 5 |
| serialvalid | 16 | 6 | 6 | 0 | 4 |
| service | 96 | 33 | 6 | 0 | 57 |
| ui-component | 599 | 367 | 17 | 1 | 214 |
| ui-string | 1589 | 695 | 177 | 81 | 636 |
| validation | 17 | 10 | 6 | 1 | 0 |
| wire | 285 | 17 | 240 | 9 | 19 |

## MISSING, por área e por quê

### format

**prefixo `format`** — 1 item

- `format.mp3` (.mp3) — som de clique do teclado virtual; não embarcamos áudio nem tocamos som

### route

**灯光协同** — 1 item

- `route.light-sync` (灯光协同) — sincronia de luz entre dispositivos não existe em lugar nenhum

### ui-component

**chunk `index.e985458e.js`** — 1 item

- `component.index.e985458e.2990.at` (at) — som de clique do teste (liga/desliga efeito sonoro): nossa página de teste é silenciosa — não abre áudio nem tem o botão de som

### ui-string

**chunk `b277685f.js`** — 81 itens

- `string.1_you_can_scroll_the_mouse_wheel_in_the_board_to_zoom_in_or_out_2_after_zooming_in_or_out_hold_the_space_key_to_drag_the_canvas_3_ctrl_z_undo_ctrl_y_redo_4_wireless_mode_upload_is_disabled_supports_writing_gif_animations_and_images_in_wired_mode` (1. You can scroll the mouse wheel in the board to zoom in or out. 2. After zooming in or out, hold the Space key to drag the canvas. 3. Ctrl+Z: Undo, Ctrl+Y: Redo. 4. Wireless mode upload is disabled, supports writing GIF animations and images in wired mode.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.1_you_can_scroll_the_mouse_wheel_in_the_board_to_zoom_in_or_out_2_after_zooming_in_or_out_hold_the_space_key_to_drag_the_canvas_3_ctrl_z_undo_ctrl_y_redo_4_wireless_mode_upload_is_disabled_supports_writing_gif_animations_and_images_in_wired_mode-893453` (1. You can scroll the mouse wheel in the board to zoom in or out. 2. After zooming in or out, hold the Space key to drag the canvas. 3. Ctrl+Z: Undo, Ctrl+Y: Redo. 4. Wireless mode upload is disabled, supports writing GIF animations and images in wired mode.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.50` (50) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.actions` (Actions) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.after_enabling_the_device_s_lights_screen_and_light_strip_will_automatically_turn_off_and_become_unusable_this_feature_may_reduce_the_device_s_performance_please_proceed_with_caution_if_you_confirm_please_click_the_confirm_button` (After enabling, the device's lights, screen, and light strip will automatically turn off and become unusable. This feature may reduce the device's performance. Please proceed with caution. If you confirm, please click the confirm button.) — a aba Iluminação não tem modo de economia de energia nem bloqueio de edição nesse modo
- `string.all_pom_magnet_king_axis` (All POM Magnet King Axis) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.at_least_one_key_with_fn_functionality_must_be_retained` (At least one key with Fn functionality must be retained) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.auto_fill_frame` (Auto fill frame) — não há preenchimento/geração automática de quadros: cada quadro é pintado à mão na grade
- `string.auto_generate_frame_animation` (Auto generate frame animation) — não há preenchimento/geração automática de quadros: cada quadro é pintado à mão na grade
- `string.bottom_out_magnetic` (Bottom-out magnetic) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.button_calibration_count_indicators_are_not_supported_in_wireless_mode` (Button calibration count indicators are not supported in wireless mode.) — a calibração do fornecedor aqui é a do mouse (L/R magnético, pressionar até o fim); nossa tela calibra o teclado por varredura 0x1C/0x1E
- `string.check_window` (Check Window) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.close` (Close) — fechar a janela é do SO; sem diálogo de saída
- `string.command_json_format_error` (Command JSON format error) — execução de comando JSON do fornecedor; nosso app não expõe essa API
- `string.compatible_with_2_4g_devices` (· Compatible with 2.4G devices) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.confirm_close` (Confirm close) — fechar a janela é do SO; sem diálogo de saída
- `string.continue` (Continue) — não há diálogo em etapas que precise de 'continuar'
- `string.crystal_jade_mag` (Crystal Jade Mag) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.cuiyu` (CuiYu) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.current_size` (Current size) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.device_initialization_failed_please_check_if_the_usb_interface_is_stable_and_if_the_device_can_be_used_normally_then_unplug_and_reconnect_the_device_and_reselect_the_device_pairing` (Device initialization failed. Please check if the USB interface is stable and if the device can be used normally. Then unplug and reconnect the device, and reselect the device pairing.) — nosso app abre HID direto: não gerencia 2.4G/Bluetooth, pareamento nem report rate sem fio
- `string.dpi` (DPI+) — código de tecla/firmware do fornecedor sem entrada nomeada na tabela de 183 keycodes (keycodes.rs::KEYCODES) nem no catálogo HID/consumer (usage.rs)
- `string.dpi-9ea3be` (DPI-) — código de tecla/firmware do fornecedor sem entrada nomeada na tabela de 183 keycodes (keycodes.rs::KEYCODES) nem no catálogo HID/consumer (usage.rs)
- `string.epomaker_duskrise_magnetic` (Epomaker Duskrise Magnetic) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.exit` (Exit) — fechar a janela é do SO; sem diálogo de saída
- `string.fn_key_cannot_be_modified` (Fn key cannot be modified) — não há trava/edição de Fn como tecla especial nesta GUI
- `string.fn_key_matrix` (Fn key matrix) — sem tecla Fn especial no editor; só HID/consumer
- `string.fn_key_swap` (Fn key swap) — sem tecla Fn especial no editor; só HID/consumer
- `string.fully_press_each_left_and_right_button_to_the_bottom_in_turn_and_hold_until_the_dot_indicator_appears_then_release_indicating_successful_calibration_of_that_button_do_not_skip_any_button_you_may_press_buttons_repeatedly_do_not_unplug_the_data_cable_during_calibration` (Fully press each left and right button to the bottom in turn, and hold until the {dot} indicator appears, then release (indicating successful calibration of that button). Do not skip any button; you may press buttons repeatedly. Do not unplug the data cable during calibration.) — a calibração do fornecedor aqui é a do mouse (L/R magnético, pressionar até o fim); nossa tela calibra o teclado por varredura 0x1C/0x1E
- `string.haimu` (Haimu) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.interstellar_magnetic_switch_pro` (Interstellar Magnetic Switch PRO) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.k35d40b6e` (带) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.low_power_mode` (Low Power Mode) — a aba Iluminação não tem modo de economia de energia nem bloqueio de edição nesse modo
- `string.magneto_gaming` (Magneto Gaming) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.mercury` (Mercury) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.mi_switch` (Mi Switch) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.microphone_operation_is_not_supported` (Microphone operation is not supported) — não há tecla de microfone no catálogo HID desta GUI
- `string.minimize_to_tray_when_closed_do_not_exit_the_program` (Minimize to tray when closed, do not exit the program) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.more` (More) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.mouse_dpi` (Mouse Dpi) — código de tecla/firmware do fornecedor sem entrada nomeada na tabela de 183 keycodes (keycodes.rs::KEYCODES) nem no catálogo HID/consumer (usage.rs)
- `string.no_frame_data_to_save` (No frame data to save) — símbolo sumiu: 'pub struct ScreenCanvas' não existe mais em screen_artlib.rs
- `string.notification_settings` (Notification settings) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.other` (Other) — rótulo de menu do app oficial; nossa sidebar fixa não tem 'mais/outros'
- `string.outemu_silent_peach` (Outemu Silent Peach) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.paste_the_canvas_lighting_javascript_code_first` (Paste the Canvas lighting JavaScript code first.) — rótulo de iluminação sem par no catálogo da aba Iluminação (EFFECTS/COVERAGE_TEXT de light_page.rs)
- `string.please_keep_at_least_one_mouse_left_button_function_before_modifying` (Please keep at least one mouse left button function before modifying) — não há editor de botões de mouse (só campos de sensor)
- `string.please_switch_to_custom_mode_first` (Please switch to custom mode first) — sem RT Stab nem presets de sensibilidade nesta GUI (só valores por campo)
- `string.pom_magnet_king` (POM Magnet King) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.press_ctrl_to_reduce_the_page_zoom_ratio` (Press Ctrl + "-" to reduce the page zoom ratio) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.purple_flame` (Purple Flame) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.purple_star` (Purple Star) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.quantum_mechanical_kit` (Quantum Mechanical Kit) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.random_color` (Random Color) — não há cor aleatória; o seletor RGB é manual
- `string.reload` (Reload) — não há recarga de página: o app é nativo, não web
- `string.reset_lighting` (Reset Lighting) — não há reset de iluminação; os presets só copiam valores para o formulário
- `string.restore_factory_settings` (Restore Factory Settings) — a guarda restaura só a tecla (Restore Key, [0x0A 0x02]); reset de fábrica do mapa/iluminação inteiro não existe nesta GUI
- `string.restoring_factory_settings_please_do_not_touch_the_device` (Restoring factory settings, please do not touch the device) — a guarda restaura só a tecla (Restore Key, [0x0A 0x02]); reset de fábrica do mapa/iluminação inteiro não existe nesta GUI
- `string.retry` (Retry) — não há recarga de página: o app é nativo, não web
- `string.screen_countdown` (Screen Countdown) — contagem regressiva na tela não existe: o painel simples não tem campo de countdown nem widget de contagem
- `string.sensitive` (Sensitive) — não há presets de sensibilidade (só valores por campo)
- `string.silent_magnetic` (Silent magnetic) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.something_went_wrong_on_this_page` (Something went wrong on this page) — não há recarga de página: o app é nativo, não web
- `string.start_on_boot` (Start on boot) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.startup_options` (Startup Options) — não há integração de bandeja/auto-start/notificações nesta GUI
- `string.still_continue` (Still continue) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.switch_to_a_larger_display_or_adjust_the_window_size` (Switch to a larger display or adjust the window size) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.temporarily_unavailable` (Temporarily unavailable) — fechar a janela é do SO; sem diálogo de saída
- `string.the_current_window_size_is_too_small_please_adjust_using_the_following_methods` (The current window size is too small Please adjust using the following methods:) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.the_device_initialization_failed_please_check_if_the_usb_interface_is_stable_and_the_device_can_be_used_normally_then_unplug_the_device_and_try_to_reconnect` (The device initialization failed. Please check if the USB interface is stable and the device can be used normally. Then, unplug the device and try to reconnect.) — não há recarga de página: o app é nativo, não web
- `string.the_window_size_may_continue_to_shrink_which_may_affect_the_user_experience_please_adjust_the_window_size` (The window size may continue to shrink, which may affect the user experience. Please adjust the window size:) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.to_ensure_the_effective_use_of_the_keyboard_please_perform_a_travel_calibration_before_the_following_situations_occur_1_plug_replace_the_switch_2_upgrade_the_firmware_3_the_keyboard_does_not_work_it_is_recommended_to_perform_travel_calibration_in_wired_mode_wireless_mode_may_have_a_larger_delay_for_travel_calibration` (To ensure the effective use of the keyboard, please perform a travel calibration before the following situations occur: 1. Plug/replace the switch 2. Upgrade the firmware 3. The keyboard does not work * It is recommended to perform travel calibration in wired mode. Wireless mode may have a larger delay for travel calibration.) — nosso método é a varredura 0x1C/0x1E, não o assistente de pressionar tecla por tecla
- `string.ttc_magnet_king_pro` (TTC Magnet King Pro) — nome de switch da biblioteca do fornecedor sem entrada nas 136 switchTypes do fornecedor (switch_catalog.rs::SWITCHES, 146 entradas); não há nome/chave para citar como par
- `string.turn_off_sound_effects` (Turn off sound effects) — não há som na GUI
- `string.turn_on_sound_effects` (Turn on sound effects) — não há som na GUI
- `string.ultimate_lighting_atmosphere` (Ultimate Lighting Atmosphere) — não há presets de sensibilidade (só valores por campo)
- `string.user` (User) — rótulo solto do dicionário do fornecedor (tecla 50%, fragmento, cor de usuário, kit) sem tela nossa
- `string.when_turned_on_the_sensor_s_maximum_performance_will_be_brought_into_play_reducing_latency_and_making_the_mouse_track_more_precise_but_it_consumes_more_power` (When turned on, the sensor's maximum performance will be brought into play, reducing latency and making the mouse track more precise, but it consumes more power.) — não há presets de sensibilidade (só valores por campo)
- `string.window_size_is_too_small` (Window size is too small) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.window_size_is_too_small_which_may_cause_some_features_to_not_work_properly_it_is_recommended_to_adjust_the_window_size_to_get_the_best_experience` (⚠️ Window size is too small, which may cause some features to not work properly. It is recommended to adjust the window size to get the best experience) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.zoom_in` (Zoom In) — aviso de janela/zoom do app web; o egui redimensiona sem aviso
- `string.zoom_out` (Zoom Out) — aviso de janela/zoom do app web; o egui redimensiona sem aviso

### validation

**validações de campo (`ui.json`)** — 1 item

- `validation.text_macro_char_limit` (macro de texto: máx. 3 caracteres (1 na variante 组合键)) — não há macro de texto (1 ou 3 caracteres); o editor só grava teclas, modificadores e delays

### wire

**família `ch585-mouse`** — 2 itens

- `wire.ch585-mouse.46.82819faf.1.4025` (SET_KEY_TRAVEL) — semântica não determinada — falta captura do fornecedor
- `wire.ch585-mouse.99.45d53ea9.1.171` (GET_KEY_MODULE) — semântica não determinada — falta captura do fornecedor

**família `ch585-receptor`** — 1 item

- `wire.ch585-receptor.af.fb90a2fd.1.3747` (GET_MENU) — semântica não determinada — falta captura do fornecedor

**família `pan1080-mouse`** — 2 itens

- `wire.pan1080-mouse.55.fde61d29.1.12097` (FEA_CMD_SET_DOWNCOUNT) — semântica não determinada — falta captura do fornecedor
- `wire.pan1080-mouse.ad.700c063d.1.175` (FEA_CMD_GETOLED_VERSION) — semântica não determinada — falta captura do fornecedor

**família `royuan-gen2`** — 4 itens

- `wire.royuan-gen2.05.9fc7ce46.1.233` (FEA_CMD_SET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.1ce4de03.1.31413` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.9fc7ce46.1.359` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor
- `wire.royuan-gen2.85.fa4a56e0.1.201` (FEA_CMD_GET_LEDONOFF) — semântica não determinada — falta captura do fornecedor

## Veredito

**Nenhum item sem linha.** Os oito extratores regeneram o consolidado item a item (4000 itens), todo `ours` de COVERED/PARTIAL aponta para caminho ou símbolo existente no repositório, todo OUT_OF_SCOPE tem motivo e nenhum `id` se repete.
