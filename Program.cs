using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace AudioKeepAlive
{
    class Program
    {
        private static AudioEngine? engine;
        private static AppConfig? currentConfig;
        private static TrayIconManager? trayIcon;
        private static bool showingMenu = false;

        // Import Windows functions to manage console
        [DllImport("kernel32.dll")]
        private static extern bool AllocConsole();

        [DllImport("kernel32.dll")]
        private static extern bool FreeConsole();

        [DllImport("kernel32.dll")]
        private static extern IntPtr GetConsoleWindow();

        [DllImport("user32.dll")]
        private static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

        private static bool hasConsole = false;

        static void Main(string[] args)
        {
            // Enable Windows Forms visual styles

            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            // Start audio engine
            currentConfig = ConfigManager.Load();
            engine = new AudioEngine(currentConfig);
            engine.Start();

            // Init tray icon (this creates the ApplicationContext)
            trayIcon = new TrayIconManager(ShowMenuFromTray, ExitFromTray);

            // If run with --silent, go straight to tray without console
            if (args.Length > 0 && args[0] == "--silent")
            {
                // Don't create console, just show notification
                trayIcon.ShowBalloon("AudioKeepAlive", "Running in background", ToolTipIcon.Info);
            }
            else
            {
                // Create console for interactive mode
                AllocConsole();
                hasConsole = true;
                
                // Set UTF-8 encoding for console output to support emojis and special characters
                Console.OutputEncoding = System.Text.Encoding.UTF8;
                
                ShowWelcome();
                RunCLI();
            }

            // Maintain the application running with the ApplicationContext of the tray icon
            Application.Run(trayIcon);
        }

        static void HideConsole()
        {
            var handle = GetConsoleWindow();
            if (handle != IntPtr.Zero)
            {
                ShowWindow(handle, SW_HIDE);
            }
        }

        static void ShowConsole()
        {
            // If there is no console, create it
            if (GetConsoleWindow() == IntPtr.Zero)
            {
                AllocConsole();
                hasConsole = true;
                Console.OutputEncoding = System.Text.Encoding.UTF8;
            }
            else
            {
                var handle = GetConsoleWindow();
                ShowWindow(handle, SW_SHOW);
            }
        }

        static void ShowMenuFromTray()
        {
            if (showingMenu) return;
            
            showingMenu = true;
            ShowConsole();
            Console.Clear();
            ShowWelcome();
            RunCLI();
            showingMenu = false;
        }

        static void ExitFromTray()
        {
            Exit();
        }

        static void RunCLI()
        {
            // Check startup status
            bool isStartupEnabled = StartupManager.IsEnabled();

            bool keepRunning = true;

            while (keepRunning)
            {
                ShowMenu(isStartupEnabled);
                string? input = Console.ReadLine()?.Trim();

                switch (input)
                {
                    case "1":
                        ConfigureSettings();
                        break;
                    case "2":
                        ViewCurrentConfig();
                        break;
                    case "3":
                        isStartupEnabled = ToggleStartup(isStartupEnabled);
                        break;
                    case "4":
                        ResetToDefaults();
                        break;
                    case "5":
                        ShowHelp();
                        break;
                    case "6":
                        CloseMenu();
                        keepRunning = false;
                        break;
                    case "7":
                    case "q":
                    case "exit":
                    case "stop":
                        Exit();
                        return;
                    default:
                        Console.WriteLine("❌ Invalid option\n");
                        break;
                }
            }

            // Closing the menu, hide the console to run in background
            HideConsole();
        }

        static void ShowWelcome()
        {
            Console.Clear();
            Console.ForegroundColor = ConsoleColor.Cyan;
            Console.WriteLine("\n🔊 AUDIO KEEP ALIVE");
            Console.ResetColor();
            Console.WriteLine("Keep your audio active on Windows");
            Console.WriteLine("\n✅ Audio engine started\n");
        }

        static void ShowMenu(bool startupEnabled)
        {
            Console.WriteLine("─────────────────────────────────────────");
            Console.WriteLine("MAIN MENU");
            Console.WriteLine("─────────────────────────────────────────");
            Console.WriteLine("1. Configure parameters");
            Console.WriteLine("2. View current configuration");
            Console.WriteLine($"3. {(startupEnabled ? "Disable" : "Enable")} startup with Windows [{(startupEnabled ? "ON" : "OFF")}]");
            Console.WriteLine("4. Restore default values");
            Console.WriteLine("5. Help");
            Console.WriteLine("6. Close menu (audio continues in background)");
            Console.WriteLine("7. Stop AudioKeepAlive");
            Console.Write("\nOption: ");
        }

        static void ConfigureSettings()
        {
            Console.Clear();
            Console.WriteLine("\n⚙️  CONFIGURATION SETTINGS\n");

            var newConfig = new AppConfig
            {
                Frequency = currentConfig!.Frequency,
                Gain = currentConfig.Gain,
                AudioThreshold = currentConfig.AudioThreshold,
                ProtectionMs = currentConfig.ProtectionMs,
                AudioConfirmMs = currentConfig.AudioConfirmMs
            };

            newConfig.Frequency = PromptDouble("Tone frequency (Hz)", currentConfig.Frequency, 1, 20000);
            newConfig.Gain = PromptDouble("Gain/volume (0.0 - 1.0)", currentConfig.Gain, 0, 1);
            newConfig.AudioThreshold = (float)PromptDouble("Audio detection threshold (0.0 - 1.0)", currentConfig.AudioThreshold, 0, 1);
            newConfig.ProtectionMs = PromptInt("Protection duration (ms)", currentConfig.ProtectionMs, 100, 60000);
            newConfig.AudioConfirmMs = PromptInt("Audio confirmation time (ms)", currentConfig.AudioConfirmMs, 10, 5000);

            if (newConfig.IsValid(out string? error))
            {
                currentConfig = newConfig;
                if (ConfigManager.Save(currentConfig))
                {
                    engine?.UpdateConfig(currentConfig);
                    Console.ForegroundColor = ConsoleColor.Green;
                    Console.WriteLine("\n✅ Configuration saved and applied successfully");
                    Console.ResetColor();
                }
            }
            else
            {
                Console.ForegroundColor = ConsoleColor.Red;
                Console.WriteLine($"\n❌ Error: {error}");
                Console.ResetColor();
            }

            Console.Write("\nPress any key to continue...");
            Console.ReadKey();
            Console.Clear();
        }

        static void ViewCurrentConfig()
        {
            Console.Clear();
            Console.WriteLine("\n📋 CURRENT CONFIGURATION\n");
            Console.WriteLine($"Frequency:             {currentConfig!.Frequency} Hz");
            Console.WriteLine($"Gain:                  {currentConfig.Gain:F4}");
            Console.WriteLine($"Audio threshold:       {currentConfig.AudioThreshold:F4}");
            Console.WriteLine($"Protection duration:   {currentConfig.ProtectionMs} ms");
            Console.WriteLine($"Audio confirmation:    {currentConfig.AudioConfirmMs} ms");
            Console.WriteLine($"\nConfig file: {ConfigManager.GetConfigPath()}");
            Console.Write("\nPress any key to continue...");
            Console.ReadKey();
            Console.Clear();
        }

        static bool ToggleStartup(bool currentlyEnabled)
        {
            bool newState = !currentlyEnabled;
            if (StartupManager.SetStartup(newState))
            {
                Console.ForegroundColor = ConsoleColor.Green;
                Console.WriteLine(newState
                    ? "\n✅ Automatic startup enabled\n"
                    : "\n✅ Automatic startup disabled\n");
                Console.ResetColor();
                Thread.Sleep(1500);
                Console.Clear();
                return newState;
            }
            else
            {
                Console.ForegroundColor = ConsoleColor.Red;
                Console.WriteLine("\n❌ Error changing automatic startup setting\n");
                Console.ResetColor();
                Thread.Sleep(2000);
                Console.Clear();
                return currentlyEnabled;
            }
        }

        static void ResetToDefaults()
        {
            Console.Write("\n⚠️  Are you sure you want to restore default values? (y/n): ");
            string? response = Console.ReadLine()?.ToLower();

            if (response == "y" || response == "yes")
            {
                currentConfig = new AppConfig();
                ConfigManager.Save(currentConfig);
                engine?.UpdateConfig(currentConfig);
                Console.ForegroundColor = ConsoleColor.Green;
                Console.WriteLine("\n✅ Configuration restored to default values\n");
                Console.ResetColor();
            }
            else
            {
                Console.WriteLine("\nOperation cancelled\n");
            }

            Thread.Sleep(1500);
            Console.Clear();
        }

        static void ShowHelp()
        {
            Console.Clear();
            Console.WriteLine("\n❓ HELP\n");
            Console.WriteLine("AUDIO KEEP ALIVE manages silence in Windows audio output");
            Console.WriteLine("to prevent unwanted device sleep, resets, or audio cut-offs.\n");

            Console.WriteLine("The application monitors system audio activity and,");
            Console.WriteLine("when silence is detected after real audio playback,");
            Console.WriteLine("temporarily maintains a low-level signal to keep");
            Console.WriteLine("the audio path active.\n");

            Console.ForegroundColor = ConsoleColor.Cyan;
            Console.WriteLine("HOW TO USE:\n");
            Console.ResetColor();
            Console.WriteLine("• Configure parameters as needed (option 1)");
            Console.WriteLine("• Close the menu with option 6 - audio protection continues");
            Console.WriteLine("• The app runs in background even if you close the window");
            Console.WriteLine("• To stop completely, reopen and use option 7\n");

            Console.WriteLine("PARAMETERS:\n");

            Console.WriteLine("• Frequency (1-20000 Hz): Protection tone frequency");
            Console.WriteLine("  Recommended: 10-20 Hz (inaudible, subsonic range)");
            Console.WriteLine("  Avoid: >100 Hz (may be audible as hum or buzz)\n");

            Console.WriteLine("• Gain (0.0-1.0): Tone volume level");
            Console.WriteLine("  Recommended: 0.001-0.01 (imperceptible but effective)");
            Console.WriteLine("  Avoid: >0.1 (may be audible, wastes power)\n");

            Console.WriteLine("• Threshold (0.0-1.0): Minimum level considered as real audio");
            Console.WriteLine("  Recommended: 0.001-0.01 (detects most audio)");
            Console.WriteLine("  Lower = Catches quieter sounds, fewer false protections");
            Console.WriteLine("  Higher = Only loud audio disables protection\n");

            Console.WriteLine("• Protection (100-60000 ms): How long to play protection tone");
            Console.WriteLine("  Recommended: 5000-10000 ms (5-10 seconds)");
            Console.WriteLine("  Lower = Saves power, may not prevent all cut-offs");
            Console.WriteLine("  Higher = Better protection, more battery/power usage\n");

            Console.WriteLine("• Confirmation (10-5000 ms): Audio must be present this long");
            Console.WriteLine("  Recommended: 100-500 ms");
            Console.WriteLine("  Lower = Faster reaction to audio");
            Console.WriteLine("  Higher = Prevents false triggers from system sounds\n");

            Console.WriteLine("COMMON USE CASES:\n");

            Console.WriteLine("• Prevent DACs or USB audio devices from entering sleep");
            Console.WriteLine("  during natural pauses in speech or dialogue");

            Console.WriteLine("• Avoid audio cut-offs when playback resumes after silence");

            Console.WriteLine("• Stabilize audio output on systems with aggressive");
            Console.WriteLine("  power management or driver behavior");

            Console.WriteLine("• Improve continuity when watching movies, interviews,");
            Console.WriteLine("  or spoken-word content with frequent pauses");

            Console.WriteLine("• Maintain a consistent audio state in professional");
            Console.WriteLine("  or semi-professional audio setups");

            Console.Write("\nPress any key to continue...");
            Console.ReadKey();
            Console.Clear();
        }

        static void CloseMenu()
        {
            Console.Clear();
            Console.ForegroundColor = ConsoleColor.Green;
            Console.WriteLine("\n✅ Menu closed. Audio protection continues in background.");
            Console.ResetColor();
            Console.WriteLine("\n   📍 The app is running in the system tray (notification area)");
            Console.WriteLine("\n   To manage it:");
            Console.WriteLine("   • Double-click the tray icon to reopen this menu");
            Console.WriteLine("   • Right-click the tray icon for options");
            Console.WriteLine("   • Select 'Exit' from tray menu to stop completely");
            Console.WriteLine("\n   Minimizing to tray in 3 seconds...\n");
            Thread.Sleep(3000);
        }

        private const int SW_HIDE = 0;
        private const int SW_SHOW = 5;

        static void Exit()
        {
            if (hasConsole)
            {
                ShowConsole();
                Console.WriteLine("\n🛑 Stopping audio engine...");
            }
            
            engine?.Stop();
            engine?.Dispose();
            
            if (hasConsole)
            {
                Console.ForegroundColor = ConsoleColor.Green;
                Console.WriteLine("✅ AudioKeepAlive stopped completely\n");
                Console.ResetColor();
                Thread.Sleep(1000);
            }
            
            trayIcon?.ExitThread();
            Application.Exit();
        }

        static double PromptDouble(string prompt, double currentValue, double min, double max)
        {
            while (true)
            {
                Console.Write($"{prompt} [{currentValue}]: ");
                string? input = Console.ReadLine()?.Trim();

                if (string.IsNullOrEmpty(input))
                    return currentValue;

                if (double.TryParse(input, out double value) && value >= min && value <= max)
                    return value;

                Console.ForegroundColor = ConsoleColor.Red;
                Console.WriteLine($"Invalid value. Must be between {min} and {max}");
                Console.ResetColor();
            }
        }

        static int PromptInt(string prompt, int currentValue, int min, int max)
        {
            while (true)
            {
                Console.Write($"{prompt} [{currentValue}]: ");
                string? input = Console.ReadLine()?.Trim();

                if (string.IsNullOrEmpty(input))
                    return currentValue;

                if (int.TryParse(input, out int value) && value >= min && value <= max)
                    return value;

                Console.ForegroundColor = ConsoleColor.Red;
                Console.WriteLine($"Invalid value. Must be between {min} and {max}");
                Console.ResetColor();
            }
        }
    }
}
