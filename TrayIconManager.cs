using System;
using System.Drawing;
using System.Windows.Forms;

namespace AudioKeepAlive
{
    public class TrayIconManager : ApplicationContext
    {
        private NotifyIcon? trayIcon;
        private readonly Action onShowMenu;
        private readonly Action onExit;

        public TrayIconManager(Action onShowMenu, Action onExit)
        {
            this.onShowMenu = onShowMenu;
            this.onExit = onExit;
            Initialize();
        }

        private void Initialize()
        {
            trayIcon = new NotifyIcon
            {
                Text = "AudioKeepAlive - Running",
                Visible = true
            };

            // Try to use the application icon, if it doesn't exist use a generic one
            try
            {
                trayIcon.Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            }
            catch
            {
                // Create a simple icon if app.ico is not available
                trayIcon.Icon = SystemIcons.Application;
            }

            // Create context menu
            var contextMenu = new ContextMenuStrip();
            
            contextMenu.Items.Add("🔊 AudioKeepAlive - Running", null, null).Enabled = false;
            contextMenu.Items.Add(new ToolStripSeparator());
            contextMenu.Items.Add("Open Menu", null, (s, e) => onShowMenu());
            contextMenu.Items.Add(new ToolStripSeparator());
            contextMenu.Items.Add("Exit", null, (s, e) => onExit());

            trayIcon.ContextMenuStrip = contextMenu;

            // Double click to open the menu
            trayIcon.DoubleClick += (s, e) => onShowMenu();
        }

        public void ShowBalloon(string title, string text, ToolTipIcon icon = ToolTipIcon.Info)
        {
            trayIcon?.ShowBalloonTip(3000, title, text, icon);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && trayIcon != null)
            {
                trayIcon.Visible = false;
                trayIcon.Dispose();
            }
            base.Dispose(disposing);
        }

        public new void ExitThread()
        {
            trayIcon?.Dispose();
            base.ExitThread();
        }
    }
}

