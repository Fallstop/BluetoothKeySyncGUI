using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace KeySync {
    static class Palette {
        public static readonly Color Paper = Color.FromArgb(18, 18, 19);
        public static readonly Color Ink = Color.FromArgb(250, 250, 250);
        public static readonly Color Muted = Color.FromArgb(171, 171, 174);
        public static readonly Color Line = Color.FromArgb(52, 52, 54);
        public static readonly Color Hover = Color.FromArgb(36, 36, 37);
        public static readonly Color Pressed = Color.FromArgb(218, 218, 220);
    }

    sealed class PairWindow : Form {
        private readonly IRadio radio;
        private readonly AccessoryList list;
        private readonly Label title = new Label(), note = new Label(), status = new Label();
        private readonly Button find = new Button(), pair = new Button(), settings = new Button();
        private readonly Timer deadline = new Timer { Interval = 45000 };
        private readonly Timer ready = new Timer { Interval = Math.Max(500, SystemInformation.DoubleClickTime) };
        private readonly Label summary = new Label { Visible = false, UseMnemonic = false, AutoEllipsis = true };
        private const string choose = "Add a device to Windows";
        private const string instructions = "Put the accessory in pairing mode on the same channel you used in Linux. " +
            "Check the device before you pair. A private address may change.";
        private Accessory queued;
        private bool pairing, complete;

        public PairWindow(Func<Control, IRadio> factory) {
            radio = factory(this);
            Text = "Bluetooth Key Sync";
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            BackColor = SystemInformation.HighContrast ? SystemColors.Window : Palette.Paper;
            ForeColor = SystemInformation.HighContrast ? SystemColors.WindowText : Palette.Ink;
            Font = new Font("Segoe UI", 10);
            AutoScaleMode = AutoScaleMode.Dpi;
            AutoScaleDimensions = new SizeF(96, 96);
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(660, 536);
            MinimumSize = new Size(610, 490);

            var logo = new PictureBox { SizeMode = PictureBoxSizeMode.Zoom };
            using (var stream = typeof(PairWindow).Assembly.GetManifestResourceStream("KeySync.logo.png"))
            using (var png = new Bitmap(stream)) logo.Image = new Bitmap(png);
            var logoImage = logo.Image;
            logo.Disposed += (s, e) => logoImage.Dispose();
            Place(logo, 30, 22, 34, 34);
            var brand = new Label { Text = "Bluetooth Key Sync", Font = new Font(Font, FontStyle.Bold) };
            Place(brand, 74, 29, 290, 28);
            title.Font = new Font("Segoe UI", 17, FontStyle.Bold);
            title.Text = choose;
            Place(title, 30, 79, 600, 42);
            note.Text = instructions;
            note.ForeColor = status.ForeColor = SystemInformation.HighContrast ? ForeColor : Palette.Muted;
            Place(note, 31, 124, 598, 53);

            list = new AccessoryList(Font);
            list.SelectedIndexChanged += (s, e) => SelectDevice();
            Place(list, 32, 177, 596, 212);
            list.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            Load += (s, e) => list.ItemHeight = (int)Math.Round(52.0 * CurrentAutoScaleDimensions.Height / 96.0);

            summary.Font = new Font("Segoe UI", 12, FontStyle.Bold);
            summary.TextAlign = ContentAlignment.MiddleLeft;
            summary.Padding = new Padding(20, 0, 20, 0);
            summary.BackColor = SystemInformation.HighContrast ? BackColor : Palette.Hover;
            Place(summary, 32, 181, 596, 150);
            summary.Anchor = AnchorStyles.Left | AnchorStyles.Right | AnchorStyles.Top;
            status.Text = "Choose Find devices to look for nearby accessories.";
            Place(status, 31, 400, 598, 48);
            status.Anchor = AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            ButtonAt(settings, "Bluetooth settings", 30, 180, false);
            ButtonAt(find, "Find devices", 289, 150, false);
            ButtonAt(pair, "Review pairing", 452, 176, true);
            settings.Anchor = AnchorStyles.Left | AnchorStyles.Bottom;
            pair.Enabled = false;
            find.Click += (s, e) => {
                if (queued != null) Back();
                else Scan();
            };
            pair.Click += (s, e) => {
                if (queued == null && !complete) Review();
                else Pair();
            };
            ready.Tick += (s, e) => {
                ready.Stop();
                if (queued != null && !pairing && !complete) SelectDevice();
            };
            settings.Click += (s, e) => {
                try { Process.Start(new ProcessStartInfo("ms-settings:bluetooth") { UseShellExecute = true }); }
                catch (Exception) { status.Text = "Open Settings, then Bluetooth & devices."; }
            };

            radio.Changed += Change;
            radio.Removed += id => { if (!pairing && !complete) list.Forget(id); };
            radio.ScanFailed += () => FinishSearch("Check that Bluetooth is on, or open Bluetooth settings.");
            deadline.Tick += (s, e) => FinishSearch(list.Items.Count == 0 ?
                "Nothing found. Check pairing mode and try again." : "Choose a device, or search again.");
            FormClosed += (s, e) => { deadline.Dispose(); ready.Dispose(); radio.Dispose(); };
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        protected override void OnHandleCreated(EventArgs e) {
            base.OnHandleCreated(e);
            if (Environment.OSVersion.Platform != PlatformID.Win32NT || SystemInformation.HighContrast) return;
            // Older window managers can decline unsupported frame attributes.
            const int immersiveDarkMode = 20, captionColor = 35, textColor = 36;
            int enabled = 1, paper = ColorTranslator.ToWin32(BackColor), ink = ColorTranslator.ToWin32(ForeColor);
            DwmSetWindowAttribute(Handle, immersiveDarkMode, ref enabled, sizeof(int));
            DwmSetWindowAttribute(Handle, captionColor, ref paper, sizeof(int));
            DwmSetWindowAttribute(Handle, textColor, ref ink, sizeof(int));
        }

        private void Place(Control control, int x, int y, int width, int height) {
            control.SetBounds(x, y, width, height);
            Controls.Add(control);
        }

        private void ButtonAt(Button button, string caption, int x, int w, bool primary) {
            button.Text = caption;
            button.FlatStyle = FlatStyle.Flat;
            button.UseVisualStyleBackColor = false;
            button.BackColor = primary ? ForeColor : BackColor;
            button.ForeColor = primary ? BackColor : ForeColor;
            button.FlatAppearance.BorderColor = primary || SystemInformation.HighContrast ? ForeColor : Palette.Line;
            if (!SystemInformation.HighContrast) {
                button.FlatAppearance.MouseOverBackColor = primary ? Palette.Pressed : Palette.Hover;
                button.FlatAppearance.MouseDownBackColor = primary ? Palette.Muted : Palette.Line;
            }
            button.Cursor = Cursors.Hand;
            if (primary) button.Font = new Font(Font, FontStyle.Bold);
            Place(button, x, 463, w, 43);
            button.Anchor = AnchorStyles.Right | AnchorStyles.Bottom;
        }

        private void Scan() {
            deadline.Stop();
            pair.Enabled = false;
            list.Items.Clear();
            status.Text = "Looking for devices…";
            find.Text = "Search again";
            deadline.Start();
            try { radio.Scan(); }
            catch (Exception) { FinishSearch("Bluetooth discovery is unavailable. Open Bluetooth settings."); }
        }

        private void FinishSearch(string message) {
            deadline.Stop();
            radio.Stop();
            if (!pairing && !complete) {
                if (queued != null) { Back(); list.ClearSelected(); }
                status.Text = message;
            }
        }

        private void Change(Accessory item) {
            if (pairing || complete) return;
            list.Change(item);
            if (list.Choice == item) SelectDevice();
        }

        private void SelectDevice() {
            if (pairing || complete) return;
            var item = list.Choice;
            if (queued != null) {
                if (item == null || !item.CanPair || item.Id != queued.Id || item.Name != queued.Name ||
                    item.Address != queued.Address || item.Mode != queued.Mode) {
                    Back();
                    status.Text = "The accessory changed. Check the device before reviewing it again.";
                } else pair.Enabled = !ready.Enabled;
                return;
            }
            pair.Enabled = item != null && item.CanPair;
            status.Text = item == null ? "Select an accessory." : (item.CanPair ?
                "One pairing queued. Review the device before applying." : "This accessory is not ready to pair.");
        }

        private void Review() {
            var item = list.Choice;
            if (pairing || item == null || !item.CanPair) return;
            queued = item;
            title.Text = "Pair this device in Windows?";
            note.Text = "Pairing may replace the previous connection on this channel. " +
                "You cannot undo a live pairing here.";
            summary.Text = item.Name + Environment.NewLine + item.Mode + "   ·   " + item.Address;
            summary.Visible = true;
            list.Visible = false;
            status.Text = "Keep the device in pairing mode and approve the Windows prompt.";
            find.Text = "Back";
            pair.Text = "Apply pairing";
            // A second click on Review must not send a pairing request.
            pair.Enabled = false;
            ready.Start();
            find.Focus();
        }

        private void Back() {
            ready.Stop();
            queued = null;
            summary.Visible = false;
            list.Visible = true;
            title.Text = choose;
            note.Text = instructions;
            find.Text = "Search again";
            pair.Text = "Review pairing";
            SelectDevice();
            list.Focus();
        }

        private void Pair() {
            if (complete) { Close(); return; }
            if (pairing || queued == null || !pair.Enabled || ready.Enabled) return;
            SelectDevice();
            if (queued == null) return;
            var item = queued;
            pairing = true;
            deadline.Stop();
            list.Enabled = find.Enabled = pair.Enabled = settings.Enabled = false;
            status.Text = "Follow the Windows pairing prompt…";
            try { radio.Pair(item.Id, Result); }
            catch (Exception) { Result(false, "Open Bluetooth settings to finish pairing."); }
        }

        private void Result(bool ok, string message) {
            if (!pairing || IsDisposed) return;
            pairing = false;
            complete = ok;
            if (!ok) {
                list.Enabled = find.Enabled = settings.Enabled = true;
                Back();
                list.Items.Clear();
                pair.Enabled = false;
                status.Text = message;
                return;
            }
            title.Text = message;
            note.Text = "Test the device here. Then restart into Linux and open Bluetooth Key Sync.";
            status.Text = "Keep Windows for this device and sync to Linux. No need to pair again.";
            pair.Text = "Done";
            pair.Enabled = true;
            find.Visible = false;
            pair.Focus();
        }
    }
}
