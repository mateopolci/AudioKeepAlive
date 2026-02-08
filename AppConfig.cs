using System;

namespace AudioKeepAlive
{
    /// <summary>
    /// Application configuration for AudioKeepAlive
    /// </summary>
    public class AppConfig
    {
        /// <summary>
        /// Frequency of the audio tone in Hz (default: 10)
        /// </summary>
        public double Frequency { get; set; } = 10;

        /// <summary>
        /// Gain/volume of the tone (0.0 to 1.0, default: 0.001)
        /// </summary>
        public double Gain { get; set; } = 0.001;

        /// <summary>
        /// Threshold to detect audio presence (default: 0.001)
        /// </summary>
        public float AudioThreshold { get; set; } = 0.001f;

        /// <summary>
        /// Duration of the protection in milliseconds (default: 2000)
        /// </summary>
        public int ProtectionMs { get; set; } = 2000;

        /// <summary>
        /// Time to confirm audio presence before allowing protection in milliseconds (default: 250)
        /// </summary>
        public int AudioConfirmMs { get; set; } = 250;

        /// <summary>
        /// Validate that the configuration has reasonable values
        /// </summary>
        public bool IsValid(out string? error)
        {
            if (Frequency < 1 || Frequency > 20000)
            {
                error = "La frecuencia debe estar entre 1 y 20000 Hz";
                return false;
            }

            if (Gain < 0 || Gain > 1)
            {
                error = "La ganancia debe estar entre 0.0 y 1.0";
                return false;
            }

            if (AudioThreshold < 0 || AudioThreshold > 1)
            {
                error = "El umbral de audio debe estar entre 0.0 y 1.0";
                return false;
            }

            if (ProtectionMs < 100 || ProtectionMs > 60000)
            {
                error = "La protección debe estar entre 100 y 60000 ms";
                return false;
            }

            if (AudioConfirmMs < 10 || AudioConfirmMs > 5000)
            {
                error = "La confirmación de audio debe estar entre 10 y 5000 ms";
                return false;
            }

            error = null;
            return true;
        }
    }
}
