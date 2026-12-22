use crate::logging::{log_error, log_info, log_warn};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const CURRENT_CONFIG_VERSION: u32 = 2;

/// Recommended frequency: 20 Hz is far below the human hearing threshold and
/// is less likely to be removed by high-pass filters than 10 Hz.
pub const DEFAULT_FREQUENCY_HZ: f64 = 20.0;
/// -66 dBFS: inaudible under normal conditions while keeping the audio stream active.
pub const DEFAULT_GAIN: f64 = 0.0005;
pub const DEFAULT_FADE_MS: u32 = 150;
pub const DEFAULT_PROTECTION_MS: u32 = 7_000;
pub const DEFAULT_AUDIO_CONFIRM_MS: u32 = 250;
pub const DEFAULT_AUDIO_THRESHOLD: f64 = 0.001;

pub const MINIMUM_FREQUENCY_HZ: f64 = 5.0;
pub const MAXIMUM_FREQUENCY_HZ: f64 = 120.0;
pub const MINIMUM_GAIN: f64 = 0.00001;
pub const MAXIMUM_GAIN: f64 = 0.01;
pub const MINIMUM_FADE_MS: u32 = 10;
pub const MAXIMUM_FADE_MS: u32 = 2_000;
pub const MINIMUM_PROTECTION_MS: u32 = 500;
pub const MAXIMUM_PROTECTION_MS: u32 = 60_000;
pub const MINIMUM_AUDIO_CONFIRM_MS: u32 = 10;
pub const MAXIMUM_AUDIO_CONFIRM_MS: u32 = 5_000;
pub const MINIMUM_AUDIO_THRESHOLD: f64 = 0.00005;
pub const MAXIMUM_AUDIO_THRESHOLD: f64 = 1.0;

// Values from the previous (.NET) version, used only to decide whether the
// user customized the configuration or kept the old defaults.
const LEGACY_DEFAULT_FREQUENCY_HZ: f64 = 10.0;
const LEGACY_DEFAULT_GAIN: f64 = 0.001;
const LEGACY_DEFAULT_AUDIO_THRESHOLD: f64 = 0.001;
const LEGACY_DEFAULT_PROTECTION_MS: u32 = 2_000;
const LEGACY_DEFAULT_AUDIO_CONFIRM_MS: u32 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalMode {
    /// The signal plays whenever protection is active.
    Continuous,
    /// The signal plays only after real audio is confirmed on the device.
    Smart,
}

impl Default for SignalMode {
    fn default() -> Self {
        Self::Continuous
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub signal_mode: SignalMode,
    #[serde(alias = "Frequency", alias = "frequency")]
    pub frequency_hz: f64,
    #[serde(alias = "Gain", alias = "gain")]
    pub gain: f64,
    pub fade_ms: u32,
    #[serde(alias = "ProtectionMs", alias = "protectionMs")]
    pub protection_ms: u32,
    #[serde(alias = "AudioConfirmMs", alias = "audioConfirmMs")]
    pub audio_confirm_ms: u32,
    #[serde(alias = "AudioThreshold", alias = "audioThreshold")]
    pub audio_threshold: f64,
    pub start_with_windows: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            signal_mode: SignalMode::Continuous,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
            gain: DEFAULT_GAIN,
            fade_ms: DEFAULT_FADE_MS,
            protection_ms: DEFAULT_PROTECTION_MS,
            audio_confirm_ms: DEFAULT_AUDIO_CONFIRM_MS,
            audio_threshold: DEFAULT_AUDIO_THRESHOLD,
            start_with_windows: true,
        }
    }
}

impl AppConfig {
    pub fn sanitized(&self) -> Self {
        let defaults = Self::default();
        let mut sanitized = self.clone();
        sanitized.config_version = CURRENT_CONFIG_VERSION;

        if !sanitized.frequency_hz.is_finite() {
            sanitized.frequency_hz = defaults.frequency_hz;
        } else {
            sanitized.frequency_hz = sanitized
                .frequency_hz
                .clamp(MINIMUM_FREQUENCY_HZ, MAXIMUM_FREQUENCY_HZ);
        }

        if !sanitized.gain.is_finite() {
            sanitized.gain = defaults.gain;
        } else {
            sanitized.gain = sanitized.gain.clamp(MINIMUM_GAIN, MAXIMUM_GAIN);
        }

        sanitized.fade_ms = sanitized
            .fade_ms
            .clamp(MINIMUM_FADE_MS, MAXIMUM_FADE_MS);
        sanitized.protection_ms = sanitized
            .protection_ms
            .clamp(MINIMUM_PROTECTION_MS, MAXIMUM_PROTECTION_MS);
        sanitized.audio_confirm_ms = sanitized
            .audio_confirm_ms
            .clamp(MINIMUM_AUDIO_CONFIRM_MS, MAXIMUM_AUDIO_CONFIRM_MS);

        if !sanitized.audio_threshold.is_finite() {
            sanitized.audio_threshold = defaults.audio_threshold;
        } else {
            sanitized.audio_threshold = sanitized
                .audio_threshold
                .clamp(MINIMUM_AUDIO_THRESHOLD, MAXIMUM_AUDIO_THRESHOLD);
        }

        sanitized
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut validation_errors = Vec::new();

        if !self.frequency_hz.is_finite()
            || self.frequency_hz < MINIMUM_FREQUENCY_HZ
            || self.frequency_hz > MAXIMUM_FREQUENCY_HZ
        {
            validation_errors.push(format!(
                "Frequency must be between {MINIMUM_FREQUENCY_HZ:.0} and {MAXIMUM_FREQUENCY_HZ:.0} Hz."
            ));
        }

        if !self.gain.is_finite() || self.gain < MINIMUM_GAIN || self.gain > MAXIMUM_GAIN {
            validation_errors.push(format!(
                "Signal level must be between {:.0} and {:.0} dBFS.",
                linear_to_dbfs(MINIMUM_GAIN),
                linear_to_dbfs(MAXIMUM_GAIN)
            ));
        }

        if self.fade_ms < MINIMUM_FADE_MS || self.fade_ms > MAXIMUM_FADE_MS {
            validation_errors.push(format!(
                "Fade duration must be between {MINIMUM_FADE_MS} and {MAXIMUM_FADE_MS} ms."
            ));
        }

        if self.protection_ms < MINIMUM_PROTECTION_MS
            || self.protection_ms > MAXIMUM_PROTECTION_MS
        {
            validation_errors.push(format!(
                "Protection duration must be between {:.1} and {:.0} s.",
                MINIMUM_PROTECTION_MS as f64 / 1000.0,
                MAXIMUM_PROTECTION_MS as f64 / 1000.0
            ));
        }

        if self.audio_confirm_ms < MINIMUM_AUDIO_CONFIRM_MS
            || self.audio_confirm_ms > MAXIMUM_AUDIO_CONFIRM_MS
        {
            validation_errors.push(format!(
                "Audio confirmation must be between {MINIMUM_AUDIO_CONFIRM_MS} and {MAXIMUM_AUDIO_CONFIRM_MS} ms."
            ));
        }

        if !self.audio_threshold.is_finite()
            || self.audio_threshold < MINIMUM_AUDIO_THRESHOLD
            || self.audio_threshold > MAXIMUM_AUDIO_THRESHOLD
        {
            validation_errors.push(format!(
                "Audio threshold must be between {:.1} and {:.0} dBFS.",
                linear_to_dbfs(MINIMUM_AUDIO_THRESHOLD),
                linear_to_dbfs(MAXIMUM_AUDIO_THRESHOLD)
            ));
        }

        if self.signal_mode == SignalMode::Smart
            && self.audio_threshold <= self.gain * 1.5
        {
            validation_errors.push(
                "In Smart mode, the audio threshold must be higher than the signal level so the protection tone is not detected as real audio."
                    .to_string(),
            );
        }

        if validation_errors.is_empty() {
            Ok(())
        } else {
            Err(validation_errors.join("\n"))
        }
    }
}

pub fn linear_to_dbfs(linear_amplitude: f64) -> f64 {
    if linear_amplitude > 0.0 {
        20.0 * linear_amplitude.log10()
    } else {
        -120.0
    }
}

pub fn dbfs_to_linear(dbfs_level: f64) -> f64 {
    10_f64.powf(dbfs_level / 20.0)
}

pub fn config_directory() -> PathBuf {
    if let Some(app_data_path) = std::env::var_os("APPDATA") {
        return PathBuf::from(app_data_path).join("AudioKeepAlive");
    }
    if let Some(user_profile_path) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(user_profile_path)
            .join("AppData")
            .join("Roaming")
            .join("AudioKeepAlive");
    }
    std::env::temp_dir().join("AudioKeepAlive")
}

pub fn config_file_path() -> PathBuf {
    config_directory().join("config.json")
}

pub fn log_file_path() -> PathBuf {
    config_directory().join("AudioKeepAlive.log")
}

pub fn load_config() -> AppConfig {
    let path = config_file_path();
    let file_contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let default_config = AppConfig::default();
            if let Err(save_error) = save_config(&default_config) {
                log_error(&format!(
                    "Could not save the initial configuration: {save_error}"
                ));
            }
            log_info("Initial configuration created with the recommended values.");
            return default_config;
        }
        Err(error) => {
            log_error(&format!(
                "Could not read {}: {error}. Falling back to the recommended values.",
                path.display()
            ));
            return AppConfig::default();
        }
    };

    match parse_config(&file_contents) {
        Ok((config, was_migrated_or_fixed)) => {
            if was_migrated_or_fixed {
                if let Err(save_error) = save_config(&config) {
                    log_warn(&format!(
                        "Could not save the migrated configuration: {save_error}"
                    ));
                } else {
                    log_info("Configuration migrated or normalized and saved.");
                }
            }
            config
        }
        Err(parse_error) => {
            log_error(&format!(
                "The configuration is not valid ({parse_error}). A backup copy will be kept and the recommended values will be used."
            ));
            let backup_path = path.with_extension("json.invalid");
            let _ = fs::copy(&path, backup_path);
            let default_config = AppConfig::default();
            let _ = save_config(&default_config);
            default_config
        }
    }
}

fn parse_config(contents: &str) -> Result<(AppConfig, bool), String> {
    let json_value: serde_json::Value =
        serde_json::from_str(contents).map_err(|error| error.to_string())?;

    let is_legacy_config = json_value
        .as_object()
        .map(|object| !object.contains_key("config_version"))
        .unwrap_or(false);

    let mut config: AppConfig =
        serde_json::from_value(json_value).map_err(|error| error.to_string())?;

    let mut should_save = false;

    if is_legacy_config {
        let legacy_values_were_untouched = nearly_equal(
            config.frequency_hz,
            LEGACY_DEFAULT_FREQUENCY_HZ,
        ) && nearly_equal(config.gain, LEGACY_DEFAULT_GAIN)
            && nearly_equal(config.audio_threshold, LEGACY_DEFAULT_AUDIO_THRESHOLD)
            && config.protection_ms == LEGACY_DEFAULT_PROTECTION_MS
            && config.audio_confirm_ms == LEGACY_DEFAULT_AUDIO_CONFIRM_MS;

        if legacy_values_were_untouched {
            // The user never customized the application: adopt the new recommended values.
            config = AppConfig::default();
        } else {
            // Preserve the user's custom values and keep the previous Smart behavior.
            config.config_version = CURRENT_CONFIG_VERSION;
            config.signal_mode = SignalMode::Smart;
            config.fade_ms = DEFAULT_FADE_MS;
        }
        should_save = true;
    }

    let sanitized_config = config.sanitized();
    if sanitized_config != config {
        config = sanitized_config;
        should_save = true;
    }

    Ok((config, should_save))
}

fn nearly_equal(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1e-12
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    let directory = config_directory();
    fs::create_dir_all(&directory).map_err(|error| {
        format!(
            "Could not create the config folder {}: {error}",
            directory.display()
        )
    })?;

    let serialized = serde_json::to_string_pretty(config)
        .map_err(|error| format!("Could not serialize the config: {error}"))?;

    let destination_path = config_file_path();
    let temporary_path = directory.join("config.json.tmp");
    fs::write(&temporary_path, serialized.as_bytes()).map_err(|error| {
        format!(
            "Could not write the temporary config file: {error}"
        )
    })?;

    if let Err(rename_error) = fs::rename(&temporary_path, &destination_path) {
        // Some antivirus tools or sync clients block atomic replacement; fall back
        // to writing directly before giving up.
        if let Err(direct_write_error) = fs::write(&destination_path, serialized.as_bytes()) {
            let _ = fs::remove_file(&temporary_path);
            return Err(format!(
                "Could not save the config ({rename_error}; {direct_write_error})"
            ));
        }
        let _ = fs::remove_file(&temporary_path);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_are_migrated_to_recommended_defaults() {
        let legacy_json = r#"{
            "Frequency": 10,
            "Gain": 0.001,
            "AudioThreshold": 0.001,
            "ProtectionMs": 2000,
            "AudioConfirmMs": 250
        }"#;

        let (config, should_save) = parse_config(legacy_json).expect("legacy config should parse");
        assert!(should_save);
        assert_eq!(config, AppConfig::default());
    }

    #[test]
    fn legacy_custom_values_are_preserved_in_smart_mode() {
        let legacy_json = r#"{
            "Frequency": 15,
            "Gain": 0.002,
            "AudioThreshold": 0.01,
            "ProtectionMs": 4000,
            "AudioConfirmMs": 300
        }"#;

        let (config, should_save) = parse_config(legacy_json).expect("legacy config should parse");
        assert!(should_save);
        assert_eq!(config.signal_mode, SignalMode::Smart);
        assert_eq!(config.frequency_hz, 15.0);
        assert_eq!(config.gain, 0.002);
        assert_eq!(config.audio_threshold, 0.01);
        assert_eq!(config.protection_ms, 4000);
        assert_eq!(config.audio_confirm_ms, 300);
        assert!(config.start_with_windows);
        assert_eq!(config.config_version, CURRENT_CONFIG_VERSION);
    }

    #[test]
    fn smart_mode_validation_rejects_threshold_below_signal() {
        let config = AppConfig {
            signal_mode: SignalMode::Smart,
            gain: 0.001,
            audio_threshold: 0.001,
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn dbfs_conversion_matches_expected_levels() {
        assert!((linear_to_dbfs(1.0) - 0.0).abs() < 1e-9);
        assert!((linear_to_dbfs(0.001) - (-60.0)).abs() < 1e-9);
        assert!((dbfs_to_linear(-60.0) - 0.001).abs() < 1e-9);
    }
}

