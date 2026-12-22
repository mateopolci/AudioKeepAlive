use crate::config::{AppConfig, SignalMode};
use crate::logging::{log_error, log_info, log_warn};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{Error as WindowsError, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
    AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_NOPERSIST, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, MMDeviceEnumerator,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToString};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const OUTPUT_SAMPLE_RATE_HZ: u32 = 48_000;
const OUTPUT_CHANNEL_COUNT: u16 = 2;
const OUTPUT_BITS_PER_SAMPLE: u16 = 32;
const OUTPUT_BLOCK_ALIGNMENT: u16 = OUTPUT_CHANNEL_COUNT * (OUTPUT_BITS_PER_SAMPLE / 8);
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 0x0003;
const STREAM_BUFFER_DURATION_100NS: i64 = 2_000_000; // 200 ms
const AUDIO_EVENT_WAIT_TIMEOUT_MS: u32 = 30;
const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(1);
const ERROR_RETRY_DELAY: Duration = Duration::from_millis(800);

#[derive(Clone, Debug, PartialEq)]
pub struct EngineStatus {
    pub enabled: bool,
    pub device_name: Option<String>,
    pub signal_playing: bool,
    pub error_message: Option<String>,
}

impl Default for EngineStatus {
    fn default() -> Self {
        Self {
            enabled: false,
            device_name: None,
            signal_playing: false,
            error_message: None,
        }
    }
}

struct EngineControlState {
    config: AppConfig,
    enabled: bool,
    shutdown_requested: bool,
}

struct EngineSharedState {
    control: Mutex<EngineControlState>,
    control_changed: Condvar,
    status: Mutex<EngineStatus>,
}

pub struct AudioEngineController {
    shared: Arc<EngineSharedState>,
    worker_thread: Option<JoinHandle<()>>,
}

#[derive(Clone)]
pub struct AudioEngineClient {
    shared: Arc<EngineSharedState>,
}

impl AudioEngineController {
    pub fn start(initial_config: AppConfig, initially_enabled: bool) -> Self {
        let shared = Arc::new(EngineSharedState {
            control: Mutex::new(EngineControlState {
                config: initial_config,
                enabled: initially_enabled,
                shutdown_requested: false,
            }),
            control_changed: Condvar::new(),
            status: Mutex::new(EngineStatus {
                enabled: initially_enabled,
                ..EngineStatus::default()
            }),
        });

        let worker_shared = Arc::clone(&shared);
        let worker_thread = thread::Builder::new()
            .name("AudioKeepAlive-Audio".to_string())
            .spawn(move || audio_worker_main(worker_shared))
            .ok();

        Self {
            shared,
            worker_thread,
        }
    }

    pub fn client(&self) -> AudioEngineClient {
        AudioEngineClient {
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn shutdown(&mut self) {
        if let Ok(mut control) = self.shared.control.lock() {
            control.shutdown_requested = true;
            control.enabled = false;
        }
        self.shared.control_changed.notify_all();

        if let Some(worker_thread) = self.worker_thread.take() {
            let _ = worker_thread.join();
        }
    }
}

impl Drop for AudioEngineController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl AudioEngineClient {
    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut control) = self.shared.control.lock() {
            control.config = config;
        }
        self.shared.control_changed.notify_all();
    }

    pub fn set_enabled(&self, is_enabled: bool) {
        if let Ok(mut control) = self.shared.control.lock() {
            control.enabled = is_enabled;
        }
        self.shared.control_changed.notify_all();
    }

    pub fn status(&self) -> EngineStatus {
        self.shared
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default()
    }
}

fn audio_worker_main(shared: Arc<EngineSharedState>) {
    // SAFETY: standard COM initialization on the dedicated audio thread.
    let com_initialization_result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninitialize_com = com_initialization_result.0 >= 0;
    if !should_uninitialize_com {
        log_warn("Could not initialize COM on the audio thread; continuing anyway.");
    }

    let mut enumerator: Option<IMMDeviceEnumerator> = None;
    let mut audio_session: Option<AudioSession> = None;
    let mut smart_state = SmartModeState::default();
    let mut published_status = EngineStatus::default();
    let mut last_device_check = Instant::now() - DEVICE_POLL_INTERVAL;
    let mut last_logged_error: Option<String> = None;

    loop {
        let (is_enabled, shutdown_requested, config) = match shared.control.lock() {
            Ok(control) => (
                control.enabled,
                control.shutdown_requested,
                control.config.clone(),
            ),
            Err(_) => break,
        };

        if shutdown_requested {
            break;
        }

        if !is_enabled {
            if let Some(session) = audio_session.take() {
                drop(session);
            }
            smart_state.reset();
            publish_status(
                &shared,
                &mut published_status,
                EngineStatus {
                    enabled: false,
                    device_name: None,
                    signal_playing: false,
                    error_message: None,
                },
            );
            wait_for_control_change(&shared, Duration::from_millis(500));
            continue;
        }

        if enumerator.is_none() {
            match unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(
                    &MMDeviceEnumerator,
                    None::<&windows::core::IUnknown>,
                    CLSCTX_ALL,
                )
            } {
                Ok(device_enumerator) => enumerator = Some(device_enumerator),
                Err(error) => {
                    let message = format!("Could not initialize WASAPI: {error}");
                    report_error_once(
                        &shared,
                        &mut published_status,
                        &mut last_logged_error,
                        message,
                    );
                    wait_for_control_change(&shared, ERROR_RETRY_DELAY);
                    continue;
                }
            }
        }

        let now = Instant::now();
        let device_check_is_due = audio_session.is_none()
            || now.duration_since(last_device_check) >= DEVICE_POLL_INTERVAL;

        if device_check_is_due {
            last_device_check = now;
            let enumerator_reference = enumerator.as_ref().expect("enumerator is initialized");

            match query_default_render_device(enumerator_reference) {
                Ok(device_info) => {
                    let needs_new_session = audio_session
                        .as_ref()
                        .map(|session| session.device_id != device_info.id)
                        .unwrap_or(true);

                    if needs_new_session {
                        if let Some(previous_session) = audio_session.take() {
                            drop(previous_session);
                        }
                        smart_state.reset();

                        match AudioSession::open(&device_info, &config) {
                            Ok(new_session) => {
                                log_info(&format!(
                                    "Using default output device: {} [{}]",
                                    device_info.name, device_info.id
                                ));
                                audio_session = Some(new_session);
                                last_logged_error = None;
                                publish_status(
                                    &shared,
                                    &mut published_status,
                                    EngineStatus {
                                        enabled: true,
                                        device_name: Some(device_info.name),
                                        signal_playing: false,
                                        error_message: None,
                                    },
                                );
                            }
                            Err(error_message) => {
                                report_error_once(
                                    &shared,
                                    &mut published_status,
                                    &mut last_logged_error,
                                    error_message,
                                );
                                wait_for_control_change(&shared, ERROR_RETRY_DELAY);
                                continue;
                            }
                        }
                    } else if let Some(session) = audio_session.as_mut() {
                        if session.device_name != device_info.name {
                            session.device_name = device_info.name.clone();
                            let was_playing_signal = published_status.signal_playing;
                            publish_status(
                                &shared,
                                &mut published_status,
                                EngineStatus {
                                    enabled: true,
                                    device_name: Some(device_info.name),
                                    signal_playing: was_playing_signal,
                                    error_message: None,
                                },
                            );
                        }
                    }
                }
                Err(error_message) => {
                    if let Some(previous_session) = audio_session.take() {
                        drop(previous_session);
                    }
                    smart_state.reset();
                    publish_status(
                        &shared,
                        &mut published_status,
                        EngineStatus {
                            enabled: true,
                            device_name: None,
                            signal_playing: false,
                            error_message: Some(error_message.clone()),
                        },
                    );
                    if last_logged_error.as_deref() != Some(error_message.as_str()) {
                        log_warn(&error_message);
                        last_logged_error = Some(error_message);
                    }
                    wait_for_control_change(&shared, ERROR_RETRY_DELAY);
                    continue;
                }
            }
        }

        let (latest_config, still_enabled, shutdown_requested) = match shared.control.lock() {
            Ok(control) => (
                control.config.clone(),
                control.enabled,
                control.shutdown_requested,
            ),
            Err(_) => break,
        };

        if shutdown_requested {
            break;
        }
        if !still_enabled {
            continue;
        }

        let Some(session) = audio_session.as_mut() else {
            continue;
        };

        let tone_should_play = match latest_config.signal_mode {
            SignalMode::Continuous => true,
            SignalMode::Smart => {
                let measured_peak = session
                    .meter
                    .as_ref()
                    .and_then(|meter| unsafe { meter.GetPeakValue().ok() })
                    .unwrap_or(0.0);
                smart_state.update(measured_peak, &latest_config, Instant::now())
            }
        };

        session.generator.configure(&latest_config, tone_should_play);

        let wait_result = unsafe { WaitForSingleObject(session.event_handle, AUDIO_EVENT_WAIT_TIMEOUT_MS) };
        let mut stream_error: Option<WindowsError> = None;
        if wait_result == WAIT_OBJECT_0 {
            if let Err(error) = session.fill_available_frames() {
                stream_error = Some(error);
            }
        }

        publish_status(
            &shared,
            &mut published_status,
            EngineStatus {
                enabled: true,
                device_name: Some(session.device_name.clone()),
                signal_playing: tone_should_play,
                error_message: None,
            },
        );

        if let Some(error) = stream_error {
            let error_code = error.code();
            if error_code == AUDCLNT_E_DEVICE_INVALIDATED {
                log_info("The default audio device was invalidated; reconnecting.");
                audio_session = None;
                smart_state.reset();
                last_device_check = Instant::now() - DEVICE_POLL_INTERVAL;
                continue;
            }

            let message = format!("Audio playback error: {error}");
            log_error(&message);
            audio_session = None;
            smart_state.reset();
            publish_status(
                &shared,
                &mut published_status,
                EngineStatus {
                    enabled: true,
                    device_name: None,
                    signal_playing: false,
                    error_message: Some(message),
                },
            );
            wait_for_control_change(&shared, ERROR_RETRY_DELAY);
        }
    }

    if let Some(session) = audio_session.take() {
        drop(session);
    }

    if should_uninitialize_com {
        unsafe {
            CoUninitialize();
        }
    }
    log_info("Audio engine stopped.");
}

fn wait_for_control_change(shared: &EngineSharedState, maximum_wait: Duration) {
    if let Ok(control_guard) = shared.control.lock() {
        let _ = shared
            .control_changed
            .wait_timeout(control_guard, maximum_wait);
    }
}

fn publish_status(
    shared: &EngineSharedState,
    published_status: &mut EngineStatus,
    new_status: EngineStatus,
) {
    if *published_status == new_status {
        return;
    }
    if published_status.signal_playing != new_status.signal_playing {
        if new_status.signal_playing {
            log_info("Protection signal started playing.");
        } else {
            log_info("Protection signal stopped playing.");
        }
    }
    *published_status = new_status.clone();
    if let Ok(mut status_guard) = shared.status.lock() {
        *status_guard = new_status;
    }
}

fn report_error_once(
    shared: &EngineSharedState,
    published_status: &mut EngineStatus,
    last_logged_error: &mut Option<String>,
    message: String,
) {
    if last_logged_error.as_deref() != Some(message.as_str()) {
        log_error(&message);
        *last_logged_error = Some(message.clone());
    }
    publish_status(
        shared,
        published_status,
        EngineStatus {
            enabled: true,
            device_name: None,
            signal_playing: false,
            error_message: Some(message),
        },
    );
}

#[derive(Default)]
struct SmartModeState {
    above_threshold_since: Option<Instant>,
    real_audio_confirmed: bool,
    protection_tone_until: Option<Instant>,
}

impl SmartModeState {
    fn reset(&mut self) {
        self.above_threshold_since = None;
        self.real_audio_confirmed = false;
        self.protection_tone_until = None;
    }

    fn update(&mut self, measured_peak: f32, config: &AppConfig, now: Instant) -> bool {
        // The protection signal itself must always stay below the detection threshold.
        let detection_threshold =
            (config.audio_threshold as f32).max((config.gain * 2.0) as f32);
        let real_audio_detected = measured_peak >= detection_threshold;

        if real_audio_detected {
            let confirmation_started_at = *self.above_threshold_since.get_or_insert(now);
            let confirmation_duration = Duration::from_millis(config.audio_confirm_ms as u64);
            if now.duration_since(confirmation_started_at) >= confirmation_duration {
                self.real_audio_confirmed = true;
            }
            // Real audio keeps the device awake on its own; the tone is only
            // needed once the device would otherwise go silent again.
            self.protection_tone_until = None;
        } else {
            self.above_threshold_since = None;
            if self.real_audio_confirmed && self.protection_tone_until.is_none() {
                self.protection_tone_until =
                    Some(now + Duration::from_millis(config.protection_ms as u64));
            }
        }

        let is_protection_tone_active = self
            .protection_tone_until
            .is_some_and(|protection_tone_end| now < protection_tone_end);

        if self
            .protection_tone_until
            .is_some_and(|protection_tone_end| now >= protection_tone_end)
        {
            self.protection_tone_until = None;
            self.real_audio_confirmed = false;
        }

        is_protection_tone_active
    }
}

struct DefaultRenderDeviceInfo {
    device: IMMDevice,
    id: String,
    name: String,
}

fn query_default_render_device(
    enumerator: &IMMDeviceEnumerator,
) -> Result<DefaultRenderDeviceInfo, String> {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .map_err(|error| format!("No default audio output device was found ({error})"))?;

    let device_id_pointer = unsafe { device.GetId() }
        .map_err(|error| format!("Could not read the audio device identifier: {error}"))?;

    let device_id = if device_id_pointer.0.is_null() {
        String::new()
    } else {
        let converted_id = unsafe { device_id_pointer.to_string() }
            .map_err(|error| format!("Could not decode the audio device identifier: {error}"))?;
        converted_id
    };
    unsafe {
        CoTaskMemFree(Some(device_id_pointer.0 as *const core::ffi::c_void));
    }

    let device_name =
        read_device_friendly_name(&device).unwrap_or_else(|| "Default audio output".to_string());

    Ok(DefaultRenderDeviceInfo {
        device,
        id: device_id,
        name: device_name,
    })
}

fn read_device_friendly_name(device: &IMMDevice) -> Option<String> {
    let property_store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    let mut property_value =
        unsafe { property_store.GetValue(&PKEY_Device_FriendlyName as *const _) }.ok()?;

    let mut string_buffer = [0u16; 512];
    let conversion_result =
        unsafe { PropVariantToString(&property_value, &mut string_buffer) }.ok();
    let _ = unsafe { PropVariantClear(&mut property_value) };
    conversion_result?;

    let string_length = string_buffer
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(string_buffer.len());
    if string_length == 0 {
        None
    } else {
        Some(String::from_utf16_lossy(&string_buffer[..string_length]))
    }
}

struct AudioSession {
    device_id: String,
    device_name: String,
    client: IAudioClient,
    render_client: IAudioRenderClient,
    meter: Option<IAudioMeterInformation>,
    event_handle: HANDLE,
    buffer_frame_count: u32,
    generator: ToneGenerator,
}

impl AudioSession {
    fn open(
        device_info: &DefaultRenderDeviceInfo,
        config: &AppConfig,
    ) -> Result<Self, String> {
        let client: IAudioClient = unsafe { device_info.device.Activate(CLSCTX_ALL, None) }
            .map_err(|error| format!("Could not activate the audio output device: {error}"))?;

        let wave_format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT_TAG,
            nChannels: OUTPUT_CHANNEL_COUNT,
            nSamplesPerSec: OUTPUT_SAMPLE_RATE_HZ,
            nAvgBytesPerSec: OUTPUT_SAMPLE_RATE_HZ * OUTPUT_BLOCK_ALIGNMENT as u32,
            nBlockAlign: OUTPUT_BLOCK_ALIGNMENT,
            wBitsPerSample: OUTPUT_BITS_PER_SAMPLE,
            cbSize: 0,
        };

        let stream_flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | AUDCLNT_STREAMFLAGS_NOPERSIST;

        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                stream_flags,
                STREAM_BUFFER_DURATION_100NS,
                0,
                &wave_format as *const WAVEFORMATEX,
                None,
            )
        }
        .map_err(|error| format!("Could not initialize the audio stream: {error}"))?;

        let event_handle = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map_err(|error| format!("Could not create the audio buffer event: {error}"))?;

        let setup_result = (|| -> Result<(IAudioRenderClient, Option<IAudioMeterInformation>, u32), String> {
            unsafe { client.SetEventHandle(event_handle) }
                .map_err(|error| format!("Could not attach the audio buffer event: {error}"))?;
            let buffer_frame_count = unsafe { client.GetBufferSize() }
                .map_err(|error| format!("Could not read the audio buffer size: {error}"))?;
            let render_client: IAudioRenderClient = unsafe { client.GetService() }
                .map_err(|error| format!("Could not access the audio render buffer: {error}"))?;
            // The endpoint meter reports the combined peak of every stream on the
            // device, which is what Smart mode needs to detect real audio from other apps.
            let meter = unsafe {
                device_info
                    .device
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
            }
            .ok();
            Ok((render_client, meter, buffer_frame_count))
        })();

        let (render_client, meter, buffer_frame_count) = match setup_result {
            Ok(setup_values) => setup_values,
            Err(error_message) => {
                unsafe {
                    let _ = CloseHandle(event_handle);
                }
                return Err(error_message);
            }
        };

        if let Err(error) = unsafe { client.Start() } {
            unsafe {
                let _ = CloseHandle(event_handle);
            }
            return Err(format!("Could not start the audio stream: {error}"));
        }

        let mut generator = ToneGenerator::new(OUTPUT_SAMPLE_RATE_HZ as f64, config);
        generator.configure(config, false);

        Ok(Self {
            device_id: device_info.id.clone(),
            device_name: device_info.name.clone(),
            client,
            render_client,
            meter,
            event_handle,
            buffer_frame_count,
            generator,
        })
    }

    fn fill_available_frames(&mut self) -> Result<(), WindowsError> {
        let current_padding = unsafe { self.client.GetCurrentPadding() }?;
        let available_frame_count = self.buffer_frame_count.saturating_sub(current_padding);
        if available_frame_count == 0 {
            return Ok(());
        }

        let buffer_pointer = unsafe { self.render_client.GetBuffer(available_frame_count) }?;

        // SAFETY: GetBuffer returns a buffer of `available_frame_count` frames in the
        // requested format (float32, 2 channels). ReleaseBuffer is called even before
        // returning any later error.
        let sample_count = available_frame_count as usize * OUTPUT_CHANNEL_COUNT as usize;
        let samples = unsafe {
            std::slice::from_raw_parts_mut(buffer_pointer as *mut f32, sample_count)
        };
        self.generator
            .fill_interleaved_stereo(samples, available_frame_count);

        unsafe { self.render_client.ReleaseBuffer(available_frame_count, 0) }?;
        Ok(())
    }
}

impl Drop for AudioSession {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event_handle);
        }
    }
}

struct ToneGenerator {
    sample_rate_hz: f64,
    phase: f64,
    current_frequency_hz: f64,
    target_frequency_hz: f64,
    current_gain: f64,
    target_gain: f64,
    envelope: f64,
    target_envelope: f64,
    envelope_step_per_sample: f64,
    frequency_smoothing_factor: f64,
    gain_smoothing_factor: f64,
}

impl ToneGenerator {
    fn new(sample_rate_hz: f64, config: &AppConfig) -> Self {
        Self {
            sample_rate_hz,
            phase: 0.0,
            current_frequency_hz: config.frequency_hz,
            target_frequency_hz: config.frequency_hz,
            current_gain: config.gain,
            target_gain: config.gain,
            envelope: 0.0,
            target_envelope: 0.0,
            envelope_step_per_sample: 1.0,
            frequency_smoothing_factor: 1.0,
            gain_smoothing_factor: 1.0,
        }
    }

    fn configure(&mut self, config: &AppConfig, tone_should_play: bool) {
        self.target_frequency_hz = config.frequency_hz;
        self.target_gain = config.gain;
        self.target_envelope = if tone_should_play { 1.0 } else { 0.0 };

        let fade_duration_seconds = (config.fade_ms as f64 / 1000.0).max(0.001);
        self.envelope_step_per_sample = 1.0 / (fade_duration_seconds * self.sample_rate_hz);

        // Exponential smoothing with a 50 ms time constant to avoid audible frequency
        // or amplitude jumps without losing responsiveness.
        let smoothing_time_constant_seconds = 0.05;
        let smoothing_factor =
            1.0 - (-1.0 / (smoothing_time_constant_seconds * self.sample_rate_hz)).exp();
        self.frequency_smoothing_factor = smoothing_factor;
        self.gain_smoothing_factor = smoothing_factor;
    }

    fn fill_interleaved_stereo(&mut self, samples: &mut [f32], frame_count: u32) {
        for frame_index in 0..frame_count as usize {
            self.current_frequency_hz +=
                (self.target_frequency_hz - self.current_frequency_hz)
                    * self.frequency_smoothing_factor;
            self.current_gain +=
                (self.target_gain - self.current_gain) * self.gain_smoothing_factor;

            if self.envelope < self.target_envelope {
                self.envelope =
                    (self.envelope + self.envelope_step_per_sample).min(self.target_envelope);
            } else if self.envelope > self.target_envelope {
                self.envelope =
                    (self.envelope - self.envelope_step_per_sample).max(self.target_envelope);
            }

            let sample_value = (std::f64::consts::TAU * self.phase).sin()
                * self.current_gain
                * self.envelope;
            let sample = sample_value as f32;

            let left_index = frame_index * OUTPUT_CHANNEL_COUNT as usize;
            if left_index + 1 < samples.len() {
                samples[left_index] = sample;
                samples[left_index + 1] = sample;
            }

            self.phase += self.current_frequency_hz / self.sample_rate_hz;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
        }
    }
}
