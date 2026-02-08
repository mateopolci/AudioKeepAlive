using System;
using Microsoft.Win32;

namespace AudioKeepAlive
{
    /// <summary>
    /// Manages the application's auto-start with Windows
    /// </summary>
    public static class StartupManager
    {
        private const string AppName = "AudioKeepAlive";
        private static readonly string RegistryKey = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

        /// <summary>
        /// Checks if the application is set to start with Windows
        /// </summary>
        public static bool IsEnabled()
        {
            try
            {
                using var key = Registry.CurrentUser.OpenSubKey(RegistryKey, false);
                return key?.GetValue(AppName) != null;
            }
            catch
            {
                return false;
            }
        }

        /// <summary>
        /// Enabling or disabling auto-start with Windows
        /// </summary>
        public static bool SetStartup(bool enable)
        {
            try
            {
                using var key = Registry.CurrentUser.OpenSubKey(RegistryKey, true);
                if (key == null)
                    return false;

                if (enable)
                {
                    string exePath = Environment.ProcessPath ?? AppContext.BaseDirectory;
                    key.SetValue(AppName, $"\"{exePath}\" --silent");
                }
                else
                {
                    key.DeleteValue(AppName, false);
                }

                return true;
            }
            catch (Exception ex)
            {
                Console.WriteLine($"❌ Error al modificar inicio automático: {ex.Message}");
                return false;
            }
        }
    }
}
