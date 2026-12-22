use crate::audio_engine::{AudioEngineClient, EngineStatus};
use crate::config::{
    config_file_path, dbfs_to_linear, linear_to_dbfs, save_config, AppConfig, SignalMode,
    CURRENT_CONFIG_VERSION, MAXIMUM_AUDIO_CONFIRM_MS, MAXIMUM_AUDIO_THRESHOLD, MAXIMUM_FADE_MS,
    MAXIMUM_FREQUENCY_HZ, MAXIMUM_GAIN, MAXIMUM_PROTECTION_MS, MINIMUM_AUDIO_CONFIRM_MS,
    MINIMUM_AUDIO_THRESHOLD, MINIMUM_FADE_MS, MINIMUM_FREQUENCY_HZ, MINIMUM_GAIN,
    MINIMUM_PROTECTION_MS,
};
use crate::logging::{log_error, log_info, log_warn};
use crate::single_instance::spawn_show_settings_event_watcher;
use crate::startup::apply_startup_registration;
use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray_icon::menu::{
    CheckMenuItem, ContextMenu, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem,
};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

const MENU_ID_TOGGLE_PROTECTION: &str = "audio_keep_alive.toggle_protection";
const MENU_ID_OPEN_SETTINGS: &str = "audio_keep_alive.open_settings";
const MENU_ID_START_WITH_WINDOWS: &str = "audio_keep_alive.start_with_windows";
const MENU_ID_QUIT: &str = "audio_keep_alive.quit";
const TRAY_ICON_STABLE_GUID: u128 = 0x4155_4449_4F4B_4545_5041_4C49_5645_0001;

const STATUS_REFRESH_INTERVAL: Duration = Duration::from_secs(1);

pub const BASE_WINDOW_WIDTH_POINTS: f32 = 660.0;
pub const BASE_WINDOW_HEIGHT_POINTS: f32 = 820.0;
pub const MINIMUM_WINDOW_WIDTH_POINTS: f32 = 500.0;
pub const MINIMUM_WINDOW_HEIGHT_POINTS: f32 = 480.0;

// The UI aims for a comfortable physical size based on the monitor height.
// At 2560x1440 this produces an effective scale of 1.5, while keeping at least
// the Windows DPI scaling on lower-resolution or already-scaled displays.
const ADAPTIVE_UI_REFERENCE_PHYSICAL_HEIGHT: f32 = 960.0;
const MINIMUM_ADAPTIVE_UI_EFFECTIVE_SCALE: f32 = 1.0;
const MAXIMUM_ADAPTIVE_UI_EFFECTIVE_SCALE: f32 = 2.0;
const ADAPTIVE_UI_MAXIMUM_WIDTH_FRACTION: f32 = 0.94;
const ADAPTIVE_UI_MAXIMUM_HEIGHT_FRACTION: f32 = 0.86;

#[derive(Clone, Copy, Debug)]
pub enum TrayAction {
    ToggleProtection,
    OpenSettings,
    ToggleStartWithWindows,
    Quit,
}

struct UiFeedback {
    text: String,
    is_error: bool,
}

impl UiFeedback {
    fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

pub struct AudioKeepAliveApplication {
    engine: AudioEngineClient,
    saved_config: AppConfig,
    draft_config: AppConfig,
    protection_enabled: bool,
    cached_status: EngineStatus,
    feedback: Option<UiFeedback>,
    executable_path: PathBuf,
    tray_icon: Option<TrayIcon>,
    tray_toggle_item: CheckMenuItem,
    tray_startup_item: CheckMenuItem,
    _tray_settings_item: MenuItem,
    _tray_quit_item: MenuItem,
    _tray_separators: (PredefinedMenuItem, PredefinedMenuItem),
    tray_actions: Arc<Mutex<Vec<TrayAction>>>,
    show_settings_requested: Arc<AtomicBool>,
    window_visible: bool,
    start_hidden_at_launch: bool,
    startup_visibility_handled: bool,
    quitting: bool,
}

#[allow(clippy::too_many_arguments)]
impl AudioKeepAliveApplication {
    pub fn new(
        creation_context: &eframe::CreationContext<'_>,
        engine: AudioEngineClient,
        config: AppConfig,
        protection_enabled: bool,
        start_hidden_at_launch: bool,
        tray_actions: Arc<Mutex<Vec<TrayAction>>>,
        show_settings_requested: Arc<AtomicBool>,
        single_instance_event_handle_raw: Option<isize>,
    ) -> Self {
        install_tray_event_handlers(&creation_context.egui_ctx, Arc::clone(&tray_actions));
        configure_adaptive_ui_scale_for_startup(creation_context);

        if let Some(event_handle_raw) = single_instance_event_handle_raw {
            let context_for_watcher = creation_context.egui_ctx.clone();
            let flag_for_watcher = Arc::clone(&show_settings_requested);
            spawn_show_settings_event_watcher(event_handle_raw, move || {
                flag_for_watcher.store(true, Ordering::SeqCst);
                context_for_watcher.request_repaint();
            });
        }

        let toggle_item = CheckMenuItem::with_id(
            MENU_ID_TOGGLE_PROTECTION,
            "Protection active",
            true,
            protection_enabled,
            None,
        );
        let open_settings_item = MenuItem::with_id(
            MENU_ID_OPEN_SETTINGS,
            "Open settings…",
            true,
            None,
        );
        let start_with_windows_item = CheckMenuItem::with_id(
            MENU_ID_START_WITH_WINDOWS,
            "Start with Windows",
            true,
            config.start_with_windows,
            None,
        );
        let quit_item = MenuItem::with_id(MENU_ID_QUIT, "Quit AudioKeepAlive", true, None);
        let separator_one = PredefinedMenuItem::separator();
        let separator_two = PredefinedMenuItem::separator();

        let tray_menu = Menu::new();
        let append_result = tray_menu.append_items(&[
            &toggle_item as &dyn IsMenuItem,
            &separator_one as &dyn IsMenuItem,
            &open_settings_item as &dyn IsMenuItem,
            &start_with_windows_item as &dyn IsMenuItem,
            &separator_two as &dyn IsMenuItem,
            &quit_item as &dyn IsMenuItem,
        ]);
        if let Err(error) = append_result {
            log_error(&format!("Could not build the tray menu: {error}"));
        }

        let tray_icon = match build_tray_icon(tray_menu, protection_enabled, &config) {
            Ok(tray_icon) => Some(tray_icon),
            Err(error_message) => {
                log_error(&error_message);
                None
            }
        };

        let executable_path = std::env::current_exe().unwrap_or_else(|error| {
            log_warn(&format!(
                "Could not resolve the executable path for auto-start: {error}"
            ));
            PathBuf::from("AudioKeepAlive.exe")
        });

        Self {
            engine,
            saved_config: config.clone(),
            draft_config: config,
            protection_enabled,
            cached_status: EngineStatus {
                enabled: protection_enabled,
                ..EngineStatus::default()
            },
            feedback: None,
            executable_path,
            tray_icon,
            tray_toggle_item: toggle_item,
            tray_startup_item: start_with_windows_item,
            _tray_settings_item: open_settings_item,
            _tray_quit_item: quit_item,
            _tray_separators: (separator_one, separator_two),
            tray_actions,
            show_settings_requested,
            window_visible: !start_hidden_at_launch,
            start_hidden_at_launch,
            startup_visibility_handled: false,
            quitting: false,
        }
    }

    fn process_pending_requests(&mut self, context: &egui::Context) {
        if self.show_settings_requested.swap(false, Ordering::SeqCst) {
            self.request_show_settings(context);
        }

        let pending_actions: Vec<TrayAction> = {
            let mut queue = self
                .tray_actions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queue.drain(..).collect()
        };

        for action in pending_actions {
            match action {
                TrayAction::ToggleProtection => {
                    let new_state = !self.protection_enabled;
                    self.set_protection_enabled(context, new_state);
                }
                TrayAction::OpenSettings => self.request_show_settings(context),
                TrayAction::ToggleStartWithWindows => self.toggle_start_with_windows(context),
                TrayAction::Quit => self.request_quit(context),
            }
        }
    }

    fn set_protection_enabled(&mut self, context: &egui::Context, should_be_enabled: bool) {
        if self.protection_enabled == should_be_enabled {
            return;
        }
        self.protection_enabled = should_be_enabled;
        self.engine.set_enabled(should_be_enabled);
        self.cached_status = self.engine.status();
        self.cached_status.enabled = should_be_enabled;
        if !should_be_enabled {
            self.cached_status.signal_playing = false;
            self.cached_status.error_message = None;
        }
        self.refresh_tray_appearance();
        log_info(if should_be_enabled {
            "Protection enabled by user."
        } else {
            "Protection paused by user."
        });
        context.request_repaint_after(Duration::from_millis(300));
    }

    fn toggle_start_with_windows(&mut self, context: &egui::Context) {
        let previous_value = self.saved_config.start_with_windows;
        let desired_value = !previous_value;

        let mut candidate_config = self.saved_config.clone();
        candidate_config.start_with_windows = desired_value;

        if let Err(error_message) = save_config(&candidate_config) {
            log_error(&error_message);
            self.feedback = Some(UiFeedback::error(error_message));
            return;
        }

        if let Err(error_message) =
            apply_startup_registration(desired_value, &self.executable_path)
        {
            log_error(&error_message);
            let _ = save_config(&self.saved_config);
            self.feedback = Some(UiFeedback::error(error_message));
            return;
        }

        self.saved_config = candidate_config;
        if self.draft_config.start_with_windows == previous_value {
            self.draft_config.start_with_windows = desired_value;
        }
        self.tray_startup_item.set_checked(desired_value);
        log_info(if desired_value {
            "Start with Windows enabled."
        } else {
            "Start with Windows disabled."
        });
        self.feedback = Some(UiFeedback::success(if desired_value {
            "AudioKeepAlive will start with Windows in active mode."
        } else {
            "AudioKeepAlive will no longer start with Windows."
        }));
        context.request_repaint();
    }

    fn apply_draft_config(&mut self, context: &egui::Context) {
        if let Err(validation_message) = self.draft_config.validate() {
            self.feedback = Some(UiFeedback::error(validation_message));
            return;
        }

        let mut candidate_config = self.draft_config.sanitized();
        candidate_config.config_version = CURRENT_CONFIG_VERSION;

        if let Err(error_message) = save_config(&candidate_config) {
            log_error(&error_message);
            self.feedback = Some(UiFeedback::error(error_message));
            return;
        }

        if let Err(error_message) =
            apply_startup_registration(candidate_config.start_with_windows, &self.executable_path)
        {
            log_error(&error_message);
            let _ = save_config(&self.saved_config);
            self.feedback = Some(UiFeedback::error(error_message));
            return;
        }

        self.saved_config = candidate_config.clone();
        self.draft_config = candidate_config.clone();
        self.engine.update_config(candidate_config);
        self.tray_startup_item.set_checked(self.saved_config.start_with_windows);
        self.refresh_tray_appearance();
        self.feedback = Some(UiFeedback::success("Changes applied."));
        log_info(&format!(
            "Settings applied: mode={:?}, frequency={} Hz, gain={} dBFS, fade={} ms, protection={} ms, confirm={} ms, threshold={} dBFS, start_with_windows={}",
            self.saved_config.signal_mode,
            self.saved_config.frequency_hz,
            linear_to_dbfs(self.saved_config.gain),
            self.saved_config.fade_ms,
            self.saved_config.protection_ms,
            self.saved_config.audio_confirm_ms,
            linear_to_dbfs(self.saved_config.audio_threshold),
            self.saved_config.start_with_windows
        ));
        context.request_repaint();
    }

    fn refresh_tray_appearance(&mut self) {
        self.tray_toggle_item.set_checked(self.protection_enabled);
        self.tray_startup_item.set_checked(self.saved_config.start_with_windows);
        if let Some(tray_icon) = &self.tray_icon {
            let tooltip = build_tray_tooltip(self.protection_enabled, &self.saved_config);
            let _ = tray_icon.set_tooltip(Some(tooltip));
        }
    }

    fn request_show_settings(&mut self, context: &egui::Context) {
        if self.quitting {
            return;
        }
        self.window_visible = true;
        context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        context.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        context.send_viewport_cmd(egui::ViewportCommand::Focus);
        context.request_repaint();
    }

    fn request_quit(&mut self, context: &egui::Context) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        log_info("Exit requested from the tray menu.");
        self.tray_icon = None;
        context.send_viewport_cmd(egui::ViewportCommand::Close);
        context.request_repaint();
    }

    fn handle_visibility_logic(&mut self, context: &egui::Context) {
        if !self.startup_visibility_handled {
            self.startup_visibility_handled = true;
            if self.start_hidden_at_launch && !self.window_visible {
                log_info("Starting hidden in the system tray.");
                context.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if self.window_visible {
                log_info("Opening the settings window.");
                context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                context.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        if context.input(|input| input.viewport().close_requested()) {
            if self.quitting {
                // Allow the application to close for real.
            } else {
                // The window close button hides the window to the system tray.
                context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                context.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.window_visible = false;
                log_info("Settings window hidden to the system tray.");
            }
        }
    }

    fn engine_summary_text(&self) -> String {
        if !self.protection_enabled {
            return "Paused by user.".to_string();
        }
        if let Some(error_message) = &self.cached_status.error_message {
            return error_message.clone();
        }
        if self.cached_status.device_name.is_none() {
            return "Waiting for an audio output device…".to_string();
        }
        if self.cached_status.signal_playing {
            match self.saved_config.signal_mode {
                SignalMode::Continuous => "Playing the protection signal continuously.".to_string(),
                SignalMode::Smart => "Playing the protection signal after detected audio.".to_string(),
            }
        } else {
            "Waiting for real audio before playing the protection signal.".to_string()
        }
    }

    fn render_settings_ui(&mut self, ui: &mut egui::Ui) {
        let context = ui.ctx().clone();

        ui.heading("AudioKeepAlive");
        ui.add(
            egui::Label::new(
                "Keeps your audio output device awake with a near-inaudible low-frequency signal.",
            )
            .wrap(),
        );
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.strong("Status");
            ui.horizontal(|ui| {
                ui.label("Protection:");
                if self.protection_enabled {
                    ui.colored_label(
                        egui::Color32::from_rgb(76, 175, 80),
                        "Active",
                    );
                } else {
                    ui.colored_label(egui::Color32::from_gray(150), "Paused");
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Output device:");
                match &self.cached_status.device_name {
                    Some(device_name) => {
                        ui.add(
                            egui::Label::new(egui::RichText::new(device_name).strong()).wrap(),
                        );
                    }
                    None => {
                        ui.label("—");
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Engine:");
                let summary = self.engine_summary_text();
                if self.cached_status.error_message.is_some() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(summary)
                                .color(egui::Color32::from_rgb(244, 67, 54)),
                        )
                        .wrap(),
                    );
                } else {
                    ui.add(egui::Label::new(summary).wrap());
                }
            });
            ui.add_space(4.0);
            let toggle_button_text = if self.protection_enabled {
                "Pause protection"
            } else {
                "Resume protection"
            };
            if ui.button(toggle_button_text).clicked() {
                let new_state = !self.protection_enabled;
                self.set_protection_enabled(&context, new_state);
            }
        });

        ui.add_space(10.0);
        ui.strong("Protection signal");
        ui.add_space(2.0);

        ui.radio_value(
            &mut self.draft_config.signal_mode,
            SignalMode::Continuous,
            "Continuous (recommended)",
        );
        ui.indent("continuous_mode_help", |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Plays the near-inaudible tone whenever protection is active, so headphones never have to wake up from complete silence.",
                    )
                    .small(),
                )
                .wrap(),
            );
        });

        ui.radio_value(
            &mut self.draft_config.signal_mode,
            SignalMode::Smart,
            "Smart",
        );
        ui.indent("smart_mode_help", |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Plays the tone only after real audio is detected and stops it during real audio. After silence, it keeps running for the protection duration.",
                    )
                    .small(),
                )
                .wrap(),
            );
        });

        ui.add_space(8.0);
        egui::Grid::new("signal_settings_grid")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label("Frequency");
                ui.add(
                    egui::Slider::new(
                        &mut self.draft_config.frequency_hz,
                        MINIMUM_FREQUENCY_HZ..=MAXIMUM_FREQUENCY_HZ,
                    )
                    .logarithmic(true)
                    .fixed_decimals(1)
                    .suffix(" Hz"),
                );
                ui.end_row();

                ui.label("Signal level");
                let mut signal_level_dbfs = round_to_one_decimal(linear_to_dbfs(self.draft_config.gain));
                let level_response = ui.add(
                    egui::Slider::new(
                        &mut signal_level_dbfs,
                        linear_to_dbfs(MINIMUM_GAIN)..=linear_to_dbfs(MAXIMUM_GAIN),
                    )
                    .fixed_decimals(1)
                    .suffix(" dBFS"),
                );
                if level_response.changed() {
                    self.draft_config.gain = dbfs_to_linear(signal_level_dbfs)
                        .clamp(MINIMUM_GAIN, MAXIMUM_GAIN);
                }
                ui.end_row();

                ui.label("Fade duration");
                ui.add(
                    egui::Slider::new(
                        &mut self.draft_config.fade_ms,
                        MINIMUM_FADE_MS..=MAXIMUM_FADE_MS,
                    )
                    .suffix(" ms"),
                );
                ui.end_row();
            });

        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Recommended: 20 Hz at -66 dBFS. Very low frequencies are far below the human hearing threshold and avoid the audible hum of higher frequencies.",
                )
                .small(),
            )
            .wrap(),
        );

        ui.add_space(10.0);
        ui.strong("Smart mode options");
        let smart_mode_selected = self.draft_config.signal_mode == SignalMode::Smart;
        ui.add_enabled_ui(smart_mode_selected, |ui| {
            egui::Grid::new("smart_mode_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Protection duration");
                    let mut protection_seconds = self.draft_config.protection_ms as f64 / 1000.0;
                    let protection_response = ui.add(
                        egui::Slider::new(&mut protection_seconds, 0.5..=60.0)
                            .fixed_decimals(1)
                            .suffix(" s"),
                    );
                    if protection_response.changed() {
                        self.draft_config.protection_ms = (protection_seconds * 1000.0)
                            .round()
                            .clamp(
                                MINIMUM_PROTECTION_MS as f64,
                                MAXIMUM_PROTECTION_MS as f64,
                            ) as u32;
                    }
                    ui.end_row();

                    ui.label("Audio confirmation");
                    ui.add(
                        egui::Slider::new(
                            &mut self.draft_config.audio_confirm_ms,
                            MINIMUM_AUDIO_CONFIRM_MS..=MAXIMUM_AUDIO_CONFIRM_MS,
                        )
                        .suffix(" ms"),
                    );
                    ui.end_row();

                    ui.label("Detection threshold");
                    let mut threshold_dbfs = round_to_one_decimal(linear_to_dbfs(
                        self.draft_config.audio_threshold,
                    ));
                    let threshold_response = ui.add(
                        egui::Slider::new(
                            &mut threshold_dbfs,
                            linear_to_dbfs(MINIMUM_AUDIO_THRESHOLD)
                                ..=linear_to_dbfs(MAXIMUM_AUDIO_THRESHOLD),
                        )
                        .fixed_decimals(1)
                        .suffix(" dBFS"),
                    );
                    if threshold_response.changed() {
                        self.draft_config.audio_threshold =
                            dbfs_to_linear(threshold_dbfs).clamp(
                                MINIMUM_AUDIO_THRESHOLD,
                                MAXIMUM_AUDIO_THRESHOLD,
                            );
                    }
                    ui.end_row();
                });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "The threshold should be above the signal level so the protection tone is not mistaken for real audio.",
                    )
                    .small(),
                )
                .wrap(),
            );
        });

        ui.add_space(10.0);
        ui.strong("Windows startup");
        ui.checkbox(
            &mut self.draft_config.start_with_windows,
            "Start AudioKeepAlive automatically with Windows (active)",
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "AudioKeepAlive starts hidden in the system tray, already playing the protection signal.",
                )
                .small(),
            )
            .wrap(),
        );

        ui.add_space(12.0);
        let has_unsaved_changes = self.draft_config != self.saved_config;
        ui.horizontal(|ui| {
            if ui.button("Restore recommended defaults").clicked() {
                self.draft_config = AppConfig::default();
                self.feedback = Some(UiFeedback::success(
                    "Recommended defaults loaded. Press \"Apply changes\" to save them.",
                ));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply_button = egui::Button::new("Apply changes");
                if ui.add_enabled(has_unsaved_changes, apply_button).clicked() {
                    self.apply_draft_config(&context);
                }
            });
        });

        if has_unsaved_changes {
            ui.add(
                egui::Label::new(
                    egui::RichText::new("You have unsaved changes.")
                        .color(egui::Color32::from_rgb(255, 193, 7)),
                )
                .wrap(),
            );
        }

        if let Some(feedback) = &self.feedback {
            let feedback_color = if feedback.is_error {
                egui::Color32::from_rgb(244, 67, 54)
            } else {
                egui::Color32::from_rgb(76, 175, 80)
            };
            ui.add(
                egui::Label::new(egui::RichText::new(&feedback.text).color(feedback_color)).wrap(),
            );
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Closing this window hides it to the system tray. Double-click the tray icon to reopen it.",
                )
                .small(),
            )
            .wrap(),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("Config file: {}", config_file_path().display()))
                    .small(),
            )
            .wrap()
            .selectable(true),
        );
    }
}

impl eframe::App for AudioKeepAliveApplication {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_pending_requests(ctx);
        self.handle_visibility_logic(ctx);

        if self.window_visible && !self.quitting {
            let latest_status = self.engine.status();
            if latest_status != self.cached_status {
                self.cached_status = latest_status;
            }
            ctx.request_repaint_after(STATUS_REFRESH_INTERVAL);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.window_visible && !self.quitting {
            return;
        }

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.render_settings_ui(ui);
                });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.tray_icon = None;
        log_info("Application window closed.");
    }
}

fn install_tray_event_handlers(
    context: &egui::Context,
    tray_actions: Arc<Mutex<Vec<TrayAction>>>,
) {
    let menu_context = context.clone();
    let menu_actions = Arc::clone(&tray_actions);
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let action = match event.id.0.as_str() {
            MENU_ID_TOGGLE_PROTECTION => Some(TrayAction::ToggleProtection),
            MENU_ID_OPEN_SETTINGS => Some(TrayAction::OpenSettings),
            MENU_ID_START_WITH_WINDOWS => Some(TrayAction::ToggleStartWithWindows),
            MENU_ID_QUIT => Some(TrayAction::Quit),
            _ => None,
        };
        if let Some(action) = action {
            push_tray_action(&menu_actions, action);
            menu_context.request_repaint();
        }
    })));

    let tray_event_context = context.clone();
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = event
        {
            push_tray_action(&tray_actions, TrayAction::OpenSettings);
            tray_event_context.request_repaint();
        }
    }));
}

fn push_tray_action(tray_actions: &Arc<Mutex<Vec<TrayAction>>>, action: TrayAction) {
    let mut queue = tray_actions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    queue.push(action);
}

fn build_tray_icon(
    tray_menu: Menu,
    is_enabled: bool,
    config: &AppConfig,
) -> Result<TrayIcon, String> {
    let icon = load_tray_icon()?;
    let tooltip = build_tray_tooltip(is_enabled, config);

    TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu) as Box<dyn ContextMenu>)
        .with_icon(icon)
        .with_tooltip(tooltip)
        .with_guid(TRAY_ICON_STABLE_GUID)
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .build()
        .map_err(|error| format!("Could not create the system tray icon: {error}"))
}

fn load_tray_icon() -> Result<Icon, String> {
    match Icon::from_resource(1, None) {
        Ok(icon) => Ok(icon),
        Err(resource_error) => {
            log_warn(&format!(
                "Could not load the embedded tray icon ({resource_error}); using a generated icon."
            ));
            let (width, height) = (32u32, 32u32);
            let rgba_pixels = generate_fallback_icon_rgba(width, height);
            Icon::from_rgba(rgba_pixels, width, height)
                .map_err(|error| format!("Could not create the fallback tray icon: {error}"))
        }
    }
}

fn generate_fallback_icon_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut rgba_pixels = vec![0u8; (width * height * 4) as usize];
    let center_x = width as f32 / 2.0;
    let center_y = height as f32 / 2.0;
    let outer_radius = width.min(height) as f32 * 0.46;
    let inner_radius = width.min(height) as f32 * 0.24;

    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 + 0.5 - center_x;
            let dy = y as f32 + 0.5 - center_y;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance <= outer_radius && distance >= inner_radius {
                let pixel_index = ((y * width + x) * 4) as usize;
                rgba_pixels[pixel_index] = 59;
                rgba_pixels[pixel_index + 1] = 130;
                rgba_pixels[pixel_index + 2] = 246;
                rgba_pixels[pixel_index + 3] = 255;
            }
        }
    }

    rgba_pixels
}

fn round_to_one_decimal(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn compute_adaptive_ui_zoom_factor(
    native_pixels_per_point: f32,
    physical_monitor_height: f32,
) -> f32 {
    let target_effective_scale = (physical_monitor_height / ADAPTIVE_UI_REFERENCE_PHYSICAL_HEIGHT)
        .clamp(MINIMUM_ADAPTIVE_UI_EFFECTIVE_SCALE, MAXIMUM_ADAPTIVE_UI_EFFECTIVE_SCALE);
    let safe_native_pixels_per_point = native_pixels_per_point.max(0.5);
    (target_effective_scale / safe_native_pixels_per_point).max(1.0)
}

fn configure_adaptive_ui_scale_for_startup(creation_context: &eframe::CreationContext<'_>) {
    let Some(winit_window) = creation_context.winit_window().cloned() else {
        return;
    };
    let Some(monitor) = winit_window
        .current_monitor()
        .or_else(|| winit_window.primary_monitor())
    else {
        return;
    };
    let monitor_physical_size = monitor.size();
    let monitor_physical_position = monitor.position();
    let native_pixels_per_point = winit_window.scale_factor() as f32;
    let physical_width = monitor_physical_size.width as f32;
    let physical_height = monitor_physical_size.height as f32;

    let zoom_factor = compute_adaptive_ui_zoom_factor(native_pixels_per_point, physical_height);
    let effective_pixels_per_point = native_pixels_per_point * zoom_factor;
    creation_context
        .egui_ctx
        .set_zoom_factor(zoom_factor);

    let maximum_width_points =
        physical_width / effective_pixels_per_point * ADAPTIVE_UI_MAXIMUM_WIDTH_FRACTION;
    let maximum_height_points =
        physical_height / effective_pixels_per_point * ADAPTIVE_UI_MAXIMUM_HEIGHT_FRACTION;
    let minimum_width_points = MINIMUM_WINDOW_WIDTH_POINTS.min(maximum_width_points);
    let minimum_height_points = MINIMUM_WINDOW_HEIGHT_POINTS.min(maximum_height_points);
    let width_points = BASE_WINDOW_WIDTH_POINTS.clamp(
        minimum_width_points,
        maximum_width_points.max(minimum_width_points),
    );
    let height_points = BASE_WINDOW_HEIGHT_POINTS.clamp(
        minimum_height_points,
        maximum_height_points.max(minimum_height_points),
    );
    let inner_width_px = (width_points * effective_pixels_per_point).round() as u32;
    let inner_height_px = (height_points * effective_pixels_per_point).round() as u32;

    let current_inner_size = winit_window.inner_size();
    let current_outer_size = winit_window.outer_size();
    let window_frame_width = current_outer_size
        .width
        .saturating_sub(current_inner_size.width);
    let window_frame_height = current_outer_size
        .height
        .saturating_sub(current_inner_size.height);
    let outer_width = inner_width_px.saturating_add(window_frame_width);
    let outer_height = inner_height_px.saturating_add(window_frame_height);
    let centered_x = monitor_physical_position.x
        + (monitor_physical_size.width.saturating_sub(outer_width) / 2) as i32;
    let centered_y = monitor_physical_position.y
        + (monitor_physical_size.height.saturating_sub(outer_height) / 2) as i32;

    let _ = winit_window
        .request_inner_size(winit::dpi::PhysicalSize::new(inner_width_px, inner_height_px));
    winit_window
        .set_outer_position(winit::dpi::PhysicalPosition::new(centered_x, centered_y));

    log_info(&format!(
        "Adaptive UI scale: monitor={}x{} px, Windows scale={:.0}%, zoom={:.2}, effective scale={:.2}, window={:.0}x{:.0} points ({}x{} px)",
        monitor_physical_size.width,
        monitor_physical_size.height,
        native_pixels_per_point * 100.0,
        zoom_factor,
        effective_pixels_per_point,
        width_points,
        height_points,
        inner_width_px,
        inner_height_px
    ));
}

fn build_tray_tooltip(is_enabled: bool, config: &AppConfig) -> String {
    if is_enabled {
        format!(
            "AudioKeepAlive - Active ({} Hz, {:.0} dBFS)",
            config.frequency_hz,
            linear_to_dbfs(config.gain)
        )
    } else {
        "AudioKeepAlive - Paused".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_approx(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.001,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn adaptive_ui_scale_covers_common_resolutions() {
        assert_approx(compute_adaptive_ui_zoom_factor(1.0, 768.0), 1.0);
        assert_approx(compute_adaptive_ui_zoom_factor(1.0, 1080.0), 1.125);
        assert_approx(compute_adaptive_ui_zoom_factor(1.25, 1440.0), 1.2);
        assert_approx(compute_adaptive_ui_zoom_factor(1.5, 2160.0), 4.0 / 3.0);
        assert_approx(compute_adaptive_ui_zoom_factor(2.0, 2160.0), 1.0);
    }

    #[test]
    fn adaptive_ui_scale_never_shrinks_below_windows_scaling() {
        assert_approx(compute_adaptive_ui_zoom_factor(1.5, 1080.0), 1.0);
        assert_approx(compute_adaptive_ui_zoom_factor(2.0, 1440.0), 1.0);
    }
}
