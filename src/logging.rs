use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static LOG_FILE_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOG_WRITE_LOCK: Mutex<()> = Mutex::new(());

const MAXIMUM_LOG_FILE_BYTES_BEFORE_ROTATION: u64 = 128 * 1024;

pub fn initialize_logging(log_file_path: PathBuf) {
    if let Some(parent_directory) = log_file_path.parent() {
        let _ = fs::create_dir_all(parent_directory);
    }

    if let Ok(metadata) = fs::metadata(&log_file_path) {
        if metadata.len() > MAXIMUM_LOG_FILE_BYTES_BEFORE_ROTATION {
            let _ = fs::write(&log_file_path, b"");
        }
    }

    let _ = LOG_FILE_PATH.set(log_file_path);
}

pub fn log_info(message: &str) {
    write_log_line("INFO", message);
}

pub fn log_warn(message: &str) {
    write_log_line("WARN", message);
}

pub fn log_error(message: &str) {
    write_log_line("ERROR", message);
}

fn write_log_line(severity_label: &str, message: &str) {
    let Some(log_file_path) = LOG_FILE_PATH.get() else {
        return;
    };

    let _guard = LOG_WRITE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let unix_timestamp_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);

    if let Ok(mut log_file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file_path)
    {
        let _ = writeln!(
            log_file,
            "[{unix_timestamp_seconds}] {severity_label}: {message}"
        );
    }
}
