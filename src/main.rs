#![windows_subsystem = "windows"]

mod application;
mod audio_engine;
mod config;
mod logging;
mod single_instance;
mod startup;

use crate::application::{
    AudioKeepAliveApplication, BASE_WINDOW_HEIGHT_POINTS, BASE_WINDOW_WIDTH_POINTS,
    MINIMUM_WINDOW_HEIGHT_POINTS, MINIMUM_WINDOW_WIDTH_POINTS,
};
use crate::audio_engine::AudioEngineController;
use crate::config::{load_config, log_file_path};
use crate::logging::{initialize_logging, log_error, log_info};
use crate::single_instance::{
    acquire_single_instance_or_notify_existing, SingleInstanceOutcome,
};
use crate::startup::apply_startup_registration;
use eframe::egui;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const APPLICATION_DISPLAY_NAME: &str = "AudioKeepAlive";
const WINDOW_ICON_RENDERED_EDGE_PIXELS: u32 = 256;
const WINDOW_ICON_RGBA_PIXELS: &[u8] = include_bytes!("../assets/app_icon_256.rgba");

fn build_application_window_icon() -> egui::IconData {
    egui::IconData {
        rgba: WINDOW_ICON_RGBA_PIXELS.to_vec(),
        width: WINDOW_ICON_RENDERED_EDGE_PIXELS,
        height: WINDOW_ICON_RENDERED_EDGE_PIXELS,
    }
}

fn main() {
    initialize_logging(log_file_path());
    log_info("AudioKeepAlive starting.");

    let command_line_arguments: Vec<String> = std::env::args().skip(1).collect();
    let launched_by_autostart = command_line_arguments
        .iter()
        .any(|argument| argument.eq_ignore_ascii_case("--autostart"));
    let settings_flag_requested = command_line_arguments
        .iter()
        .any(|argument| argument.eq_ignore_ascii_case("--settings"));
    let open_settings_on_launch = settings_flag_requested || !launched_by_autostart;
    log_info(&format!(
        "Launch options: autostart={launched_by_autostart}, settings={settings_flag_requested}, show_window={open_settings_on_launch}"
    ));

    let single_instance_guard = match acquire_single_instance_or_notify_existing(
        open_settings_on_launch,
    ) {
        Ok(SingleInstanceOutcome::ExistingInstanceNotified) => {
            log_info("Another instance is already running; exiting.");
            return;
        }
        Ok(SingleInstanceOutcome::PrimaryInstance(guard)) => guard,
        Err(error_message) => {
            log_error(&error_message);
            return;
        }
    };

    let config = load_config();

    let executable_path = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            log_error(&format!(
                "Could not resolve the executable path for Windows startup: {error}"
            ));
            std::path::PathBuf::from("AudioKeepAlive.exe")
        }
    };

    if let Err(error_message) =
        apply_startup_registration(config.start_with_windows, &executable_path)
    {
        log_error(&error_message);
    }

    let mut audio_engine_controller = AudioEngineController::start(config.clone(), true);
    let audio_engine_client = audio_engine_controller.client();

    let tray_action_queue: Arc<Mutex<Vec<application::TrayAction>>> =
        Arc::new(Mutex::new(Vec::new()));
    let show_settings_requested = Arc::new(AtomicBool::new(false));
    let single_instance_event_handle_raw =
        Some(single_instance_guard.show_settings_event_handle_as_isize());
    let start_hidden_at_launch = launched_by_autostart && !settings_flag_requested;

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APPLICATION_DISPLAY_NAME)
            .with_inner_size([BASE_WINDOW_WIDTH_POINTS, BASE_WINDOW_HEIGHT_POINTS])
            .with_min_inner_size([MINIMUM_WINDOW_WIDTH_POINTS, MINIMUM_WINDOW_HEIGHT_POINTS])
            .with_resizable(true)
            .with_clamp_size_to_monitor_size(true)
            .with_visible(!start_hidden_at_launch)
            .with_icon(build_application_window_icon())
            .with_app_id("AudioKeepAlive"),
        centered: true,
        ..Default::default()
    };

    let application_result = eframe::run_native(
        APPLICATION_DISPLAY_NAME,
        native_options,
        Box::new(move |creation_context| {
            let application = AudioKeepAliveApplication::new(
                creation_context,
                audio_engine_client,
                config,
                true,
                start_hidden_at_launch,
                tray_action_queue,
                show_settings_requested,
                single_instance_event_handle_raw,
            );
            Ok(Box::new(application))
        }),
    );

    if let Err(error) = application_result {
        log_error(&format!("The graphical application stopped unexpectedly: {error}"));
    }

    audio_engine_controller.shutdown();
    log_info("AudioKeepAlive exited.");
    drop(single_instance_guard);
}
