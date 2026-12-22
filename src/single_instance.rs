use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS, HANDLE, WIN32_ERROR};
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
};

const SINGLE_INSTANCE_MUTEX_NAME: &str = r"Local\AudioKeepAlive.SingleInstance.Mutex";
const SHOW_SETTINGS_EVENT_NAME: &str = r"Local\AudioKeepAlive.ShowSettings.Event";

pub enum SingleInstanceOutcome {
    PrimaryInstance(SingleInstanceGuard),
    ExistingInstanceNotified,
}

pub struct SingleInstanceGuard {
    mutex_handle: HANDLE,
    show_settings_event_handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn show_settings_event_handle_as_isize(&self) -> isize {
        self.show_settings_event_handle.0 as isize
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.show_settings_event_handle.is_invalid() {
                let _ = CloseHandle(self.show_settings_event_handle);
            }
            if !self.mutex_handle.is_invalid() {
                let _ = CloseHandle(self.mutex_handle);
            }
        }
    }
}

pub fn acquire_single_instance_or_notify_existing(
    request_show_settings: bool,
) -> Result<SingleInstanceOutcome, String> {
    let mutex_name_wide = wide_null_terminated(SINGLE_INSTANCE_MUTEX_NAME);

    let mutex_handle = unsafe {
        SetLastError(WIN32_ERROR(0));
        CreateMutexW(None, false, PCWSTR(mutex_name_wide.as_ptr()))
    }
    .map_err(|error| format!("Could not create the single-instance mutex: {error}"))?;

    let mutex_already_existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    if mutex_already_existed {
        unsafe {
            let _ = CloseHandle(mutex_handle);
        }

        if request_show_settings {
            notify_existing_instance_to_show_settings()?;
        }

        return Ok(SingleInstanceOutcome::ExistingInstanceNotified);
    }

    let event_name_wide = wide_null_terminated(SHOW_SETTINGS_EVENT_NAME);
    let show_settings_event_handle = match unsafe {
        CreateEventW(None, false, false, PCWSTR(event_name_wide.as_ptr()))
    } {
        Ok(event_handle) => event_handle,
        Err(error) => {
            unsafe {
                let _ = CloseHandle(mutex_handle);
            }
            return Err(format!(
                "Could not create the application activation event: {error}"
            ));
        }
    };

    Ok(SingleInstanceOutcome::PrimaryInstance(SingleInstanceGuard {
        mutex_handle,
        show_settings_event_handle,
    }))
}

fn notify_existing_instance_to_show_settings() -> Result<(), String> {
    let event_name_wide = wide_null_terminated(SHOW_SETTINGS_EVENT_NAME);

    // The primary instance creates the event right after the mutex; retry briefly
    // to cover that small startup window.
    for _attempt in 0..25 {
        // SAFETY: the name is a valid null-terminated UTF-16 string for the duration of the call.
        match unsafe {
            OpenEventW(
                EVENT_MODIFY_STATE,
                false,
                PCWSTR(event_name_wide.as_ptr()),
            )
        } {
            Ok(event_handle) => {
                // SAFETY: the handle belongs to this process and is closed right after.
                let signal_result = unsafe { SetEvent(event_handle) };
                // SAFETY: the handle was opened successfully and is not used again.
                unsafe {
                    let _ = CloseHandle(event_handle);
                }
                signal_result.map_err(|error| {
                    format!("Could not notify the existing instance: {error}")
                })?;
                return Ok(());
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }

    Err("Could not contact the existing AudioKeepAlive instance.".to_string())
}

pub fn spawn_show_settings_event_watcher(
    event_handle_raw: isize,
    on_show_settings_requested: impl Fn() + Send + 'static,
) {
    thread::spawn(move || {
        let event_handle = HANDLE(event_handle_raw as *mut core::ffi::c_void);
        loop {
            // SAFETY: the handle belongs to the primary instance, which lives while
            // the process is running.
            let wait_result = unsafe { WaitForSingleObject(event_handle, u32::MAX) };
            if wait_result != WAIT_OBJECT_0 {
                break;
            }
            on_show_settings_requested();
        }
    });
}

fn wide_null_terminated(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
