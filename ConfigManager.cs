using System;
using System.IO;
using System.Text.Json;

namespace AudioKeepAlive
{
    /// <summary>
    /// Manages loading and saving of the configuration
    /// </summary>
    public static class ConfigManager
    {
        private static readonly string ConfigPath = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            "AudioKeepAlive",
            "config.json"
        );

        /// <summary>
        /// Loads the configuration from the file. If it doesn't exist, returns default configuration.
        /// </summary>
        public static AppConfig Load()
        {
            try
            {
                if (File.Exists(ConfigPath))
                {
                    string json = File.ReadAllText(ConfigPath);
                    var config = JsonSerializer.Deserialize<AppConfig>(json);
                    return config ?? new AppConfig();
                }
            }
            catch (Exception ex)
            {
                Console.WriteLine($"⚠️  Error al cargar configuración: {ex.Message}");
                Console.WriteLine("Usando configuración por defecto.");
            }

            return new AppConfig();
        }

        /// <summary>
        /// Saves the configuration to the file
        /// </summary>
        public static bool Save(AppConfig config)
        {
            try
            {
                string? directory = Path.GetDirectoryName(ConfigPath);
                if (directory != null && !Directory.Exists(directory))
                {
                    Directory.CreateDirectory(directory);
                }

                var options = new JsonSerializerOptions
                {
                    WriteIndented = true
                };

                string json = JsonSerializer.Serialize(config, options);
                File.WriteAllText(ConfigPath, json);
                return true;
            }
            catch (Exception ex)
            {
                Console.WriteLine($"❌ Error al guardar configuración: {ex.Message}");
                return false;
            }
        }

        /// <summary>
        /// Gets the path of the configuration file
        /// </summary>
        public static string GetConfigPath() => ConfigPath;
    }
}
