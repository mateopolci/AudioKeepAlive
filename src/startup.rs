use std::path::Path;
use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
use winreg::RegKey;

const WINDOWS_RUN_REGISTRY_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_VALUE_NAME: &str = "AudioKeepAlive";
const AUTOSTART_ARGUMENT: &str = "--autostart";

pub fn apply_startup_registration(
    should_start_with_windows: bool,
    executable_path: &Path,
) -> Result<(), String> {
    let current_user_registry = RegKey::predef(HKEY_CURRENT_USER);

    if should_start_with_windows {
        let run_key = current_user_registry
            .open_subkey_with_flags(WINDOWS_RUN_REGISTRY_KEY, KEY_SET_VALUE)
            .map_err(|error| {
                format!("Could not open the Windows startup registry key: {error}")
            })?;

        let executable_text = executable_path.to_string_lossy();
        let startup_command = format!("\"{executable_text}\" {AUTOSTART_ARGUMENT}");
        run_key.set_value(STARTUP_VALUE_NAME, &startup_command).map_err(|error| {
            format!("Could not register auto-start with Windows: {error}")
        })?;
    } else {
        match current_user_registry.open_subkey_with_flags(WINDOWS_RUN_REGISTRY_KEY, KEY_SET_VALUE) {
            Ok(run_key) => match run_key.delete_value(STARTUP_VALUE_NAME) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "Could not remove auto-start with Windows: {error}"
                    ));
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not open the Windows startup registry key: {error}"
                ));
            }
        }
    }

    Ok(())
}
