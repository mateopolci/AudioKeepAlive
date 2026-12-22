# AudioKeepAlive

A lightweight native Windows system-tray app that prevents USB DACs, headphones and audio interfaces from going to sleep or cutting off during silence. It keeps the audio stream alive with a near-inaudible low-frequency tone.

Written in Rust with a native WASAPI engine and a minimal `egui` settings window. No .NET runtime and no console window.

## Features

- **System-tray app**: right-click for quick ON/OFF, settings, Windows startup and exit; double-click the tray icon to open settings.
- **Starts ON**: launching AudioKeepAlive immediately enables protection, so devices never need a wake-up delay when audio starts from silence.
- **Continuous mode by default**: plays the near-inaudible protection signal whenever protection is active.
- **Smart mode**: optional legacy behavior that detects real audio on the endpoint, stops the tone during playback and keeps it running for a configurable time after the device goes silent.
- **Starts with Windows by default**: registers itself in the current user's Run key and launches hidden in the tray, already active.
- **Follows device changes**: switches automatically to the new default playback device.
- **Single instance**: launching again opens the existing instance's settings window.
- **English settings window** with live status, output-device name and validation.
- **Resolution-adaptive UI**: scales fonts and controls for the monitor's physical height and Windows DPI scaling, and keeps the window centered within the available screen space.

## Recommended defaults

| Setting | Default | Notes |
|---------|---------|-------|
| Signal mode | Continuous | Avoids cold-start wake-up delays from complete silence. |
| Frequency | 20 Hz | Subsonic. Far below the human hearing threshold and less likely to be removed by high-pass filters than 10 Hz. |
| Signal level | -66 dBFS (linear 0.0005) | Effectively inaudible while keeping the audio path and DAC active. |
| Fade duration | 150 ms | Phase- and gain-smoothed ramps avoid clicks. |
| Protection duration (Smart) | 7 s | How long to keep the tone after real audio goes silent. |
| Audio confirmation (Smart) | 250 ms | Real audio must persist this long to be confirmed. |
| Detection threshold (Smart) | -60 dBFS | Must be above the signal level so the tone does not trigger detection. |

### Why these defaults?

Human hearing is least sensitive at very low frequencies: at 20 Hz the threshold of hearing is roughly 78 dB SPL (ISO 226), compared with about 0 dB SPL at 1 kHz. A 20 Hz tone at -66 dBFS is far below that threshold even at high playback volume, yet it still produces a valid non-silent audio stream that keeps the device powered and its clock running.

20 Hz is preferred over 10 Hz because 10 Hz is closer to DC and is more likely to be filtered out by DC-blocking or high-pass stages, while still being inaudible. Higher frequencies (roughly above 100 Hz) risk audible hum, and high frequencies can be heard by young ears and pets. The 150 ms fade and exponential smoothing prevent clicks when the signal starts, stops or changes frequency.

## Installation

### Prebuilt binary

Place `AudioKeepAlive.exe` in a folder of your choice and run it. It enables protection and registers itself to start with Windows. The registry entry points to the executable's current path, so if you move the exe, run it once from the new location to refresh the entry.

### Build from source

Requires the Rust toolchain (stable) and the MSVC Build Tools with the Windows SDK.

```powershell
cargo build --release
```

The executable is written to `target\release\AudioKeepAlive.exe`. The Windows icon and version metadata are embedded from `app.ico` by `build.rs`.

Run the tests with:

```powershell
cargo test
```

## Usage

- Launch `AudioKeepAlive.exe`: protection starts ON and the settings window opens.
- Launch with `--autostart` (used by Windows startup): protection starts ON, hidden in the system tray.
- Launch with `--settings`: open the settings window on launch (also used to wake an existing instance).
- Tray menu:
  - **Protection active**: check/uncheck to enable or pause the tone at runtime (not persisted).
  - **Open settings…**: show the settings window.
  - **Start with Windows**: toggle the Windows Run registry entry.
  - **Quit AudioKeepAlive**: stop the audio engine and exit.
- Double-click the tray icon to open settings.
- Closing the settings window hides it to the tray; the app keeps running.

## Configuration

The configuration is stored at `%APPDATA%\AudioKeepAlive\config.json`:

```json
{
  "config_version": 2,
  "signal_mode": "continuous",
  "frequency_hz": 20.0,
  "gain": 0.0005,
  "fade_ms": 150,
  "protection_ms": 7000,
  "audio_confirm_ms": 250,
  "audio_threshold": 0.001,
  "start_with_windows": true
}
```

- `signal_mode`: `"continuous"` or `"smart"`.
- `frequency_hz`: 5-120 Hz.
- `gain`: linear amplitude 0.00001-0.01 (shown in dBFS in the UI, -100 to -20 dBFS).
- `fade_ms`: 10-2000 ms.
- `protection_ms`: 500-60000 ms (Smart mode).
- `audio_confirm_ms`: 10-5000 ms (Smart mode).
- `audio_threshold`: linear amplitude 0.00005-1.0 (Smart mode; must be above the signal level).
- `start_with_windows`: whether the Run registry entry is kept.

### Migration from the previous .NET version

The old `config.json` using PascalCase keys (`Frequency`, `Gain`, `AudioThreshold`, `ProtectionMs`, `AudioConfirmMs`) is migrated automatically:

- If it still had the old default values, it is upgraded to the new recommended defaults (20 Hz, -66 dBFS, Continuous mode).
- If you had customized it, your values are preserved and Smart mode is selected to keep the previous behavior.

An invalid config file is backed up as `config.json.invalid` and replaced with the defaults.

## Files

- Config: `%APPDATA%\AudioKeepAlive\config.json`
- Log (small, rotated at 128 KB): `%APPDATA%\AudioKeepAlive\AudioKeepAlive.log`
- Startup registry value: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\AudioKeepAlive` = `"<path>\AudioKeepAlive.exe" --autostart`

## Requirements

- Windows 10 or Windows 11 (x64).

## License

MIT License. See [LICENSE](LICENSE).
