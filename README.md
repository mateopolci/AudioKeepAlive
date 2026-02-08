# 🔊 AudioKeepAlive

A Windows utility that prevents audio devices from entering sleep mode or cutting off during silence by maintaining a low-level subsonic signal.

## What It Does

AudioKeepAlive monitors your system audio and automatically plays an imperceptible protection tone during silent periods that follow real audio playback. This prevents:

- USB DACs and audio interfaces from entering sleep mode
- Audio cut-offs when playback resumes after pauses
- Unwanted device resets or state changes
- Clicks, pops, or delays when audio restarts

The application runs silently in the system tray and only activates protection after detecting actual audio, avoiding unnecessary processing.

## Use Cases

- **DAC/USB Audio Users**: Keep external audio devices active during natural pauses in speech or dialogue
- **Content Consumption**: Eliminate audio interruptions when watching movies, interviews, or podcasts with frequent silences
- **Professional Audio**: Maintain consistent audio state in recording or production environments
- **Power Management Issues**: Stabilize systems with aggressive audio driver power management

## Installation

### Download Release
Download the latest release from the [Releases](../../releases) page and extract to your preferred location.

### Build from Source
Requires .NET 9.0 SDK:

```bash
dotnet publish -c Release
```

The compiled application will be in `bin/Release/net9.0-windows/win-x64/`

## Usage

1. Run `AudioKeepAlive.exe`
2. Configure parameters if needed (option 1 in menu)
3. Close menu (option 6) - protection continues in background
4. App runs in system tray:
   - Double-click tray icon to reopen menu
   - Right-click for quick options
   - Select 'Exit' to stop completely

### Silent Mode
Run with `--silent` flag to start directly in tray without showing the console.

### Startup with Windows
Enable automatic startup from the main menu (option 3). The app will launch silently on Windows boot.

## Configuration

| Parameter | Range | Default | Description |
|-----------|-------|---------|-------------|
| **Frequency** | 1-20000 Hz | 20 Hz | Protection tone frequency. Use 10-20 Hz (subsonic, inaudible). Avoid >100 Hz (audible hum). |
| **Gain** | 0.0-1.0 | 0.005 | Tone volume. Use 0.001-0.01 (imperceptible but effective). Avoid >0.1 (audible). |
| **Threshold** | 0.0-1.0 | 0.005 | Minimum level considered real audio. Lower = detects quieter sounds. Higher = only loud audio triggers protection. |
| **Protection** | 100-60000 ms | 7000 ms | How long to maintain protection tone. Longer = better protection but more power usage. |
| **Confirmation** | 10-5000 ms | 200 ms | Audio must persist this long to be considered real. Higher prevents false triggers from system sounds. |

## Requirements

- Windows 10/11
- .NET 9.0 Runtime (included in self-contained builds)

## License

MIT License - See [LICENSE](LICENSE) file for details
