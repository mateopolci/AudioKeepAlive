using System;
using System.Threading;
using NAudio.CoreAudioApi;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;

namespace AudioKeepAlive
{
    /// <summary>
    /// Audio engine that keeps the audio device active
    /// </summary>
    public class AudioEngine : IDisposable
    {
        private WaveOutEvent? waveOut;
        private SignalGenerator? signal;
        private AppConfig config;
        private volatile bool running;
        private Thread? engineThread;

        public AudioEngine(AppConfig config)
        {
            this.config = config;
        }

        /// <summary>
        /// Starts the audio engine
        /// </summary>
        public void Start()
        {
            if (running)
                return;

            running = true;
            engineThread = new Thread(Run) { IsBackground = true };
            engineThread.Start();
        }

        /// <summary>
        /// Detiene el motor de audio
        /// Stops the audio engine
        /// </summary>
        public void Stop()
        {
            running = false;
            engineThread?.Join(1000);
            StopTone();
        }

        /// <summary>
        /// Updates the configuration in real-time
        /// </summary>
        public void UpdateConfig(AppConfig newConfig)
        {
            this.config = newConfig;
            if (signal != null)
            {
                signal.Frequency = config.Frequency;
                signal.Gain = config.Gain;
            }
        }

        private void Run()
        {
            var device = new MMDeviceEnumerator()
                .GetDefaultAudioEndpoint(DataFlow.Render, Role.Multimedia);

            signal = new SignalGenerator()
            {
                Frequency = config.Frequency,
                Gain = config.Gain,
                Type = SignalGeneratorType.Sin
            };

            waveOut = new WaveOutEvent();
            waveOut.Init(signal);

            bool protectionActive = false;
            bool silenceProtected = false;
            bool audioConfirmed = false;

            DateTime audioStart = DateTime.MinValue;
            DateTime protectionStart = DateTime.MinValue;

            while (running)
            {
                float peak = device.AudioMeterInformation.MasterPeakValue;
                bool hasAudio = peak > config.AudioThreshold;

                if (hasAudio)
                {
                    if (audioStart == DateTime.MinValue)
                        audioStart = DateTime.Now;

                    if (!audioConfirmed &&
                        (DateTime.Now - audioStart).TotalMilliseconds >= config.AudioConfirmMs)
                    {
                        audioConfirmed = true;
                        silenceProtected = false;
                    }

                    if (protectionActive)
                        StopTone();

                    protectionActive = false;
                }
                else
                {
                    audioStart = DateTime.MinValue;

                    if (audioConfirmed && !silenceProtected && !protectionActive)
                    {
                        StartTone();
                        protectionActive = true;
                        protectionStart = DateTime.Now;
                    }
                }

                if (protectionActive &&
                    (DateTime.Now - protectionStart).TotalMilliseconds >= config.ProtectionMs)
                {
                    StopTone();
                    protectionActive = false;
                    silenceProtected = true;
                    audioConfirmed = false;
                }

                Thread.Sleep(50);
            }
        }

        private void StartTone() => waveOut?.Play();
        private void StopTone() => waveOut?.Stop();

        public void Dispose()
        {
            Stop();
            waveOut?.Dispose();
            signal = null;
        }
    }
}
