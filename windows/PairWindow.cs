using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace KeySync {
    static class Palette {
        public static readonly Color Paper = Color.FromArgb(27, 29, 50);
        public static readonly Color Ink = Color.FromArgb(245, 246, 255);
        public static readonly Color Muted = Color.FromArgb(177, 182, 209);
        public static readonly Color Line = Color.FromArgb(65, 69, 97);
        public static readonly Color Hover = Color.FromArgb(48, 55, 105);
        public static readonly Color Gold = Color.FromArgb(255, 211, 92);
        public static readonly Color Blue = Color.FromArgb(83, 89, 245);
        public static readonly Color DeepBlue = Color.FromArgb(48, 55, 191);
        public static readonly Color Pressed = Color.FromArgb(255, 183, 58);
    }

    sealed class PairWindow : Form {
        private readonly IRadio radio;
        private readonly AccessoryList list;
        private readonly Label title = new Label(), note = new Label(), status = new Label();
        private readonly Button find = new Button(), pair = new Button(), settings = new Button();
        private readonly Timer deadline = new Timer { Interval = 45000 };
        private readonly Timer ready = new Timer { Interval = Math.Max(500, SystemInformation.DoubleClickTime) };
        private readonly Label summary = new Label { Visible = false, UseMnemonic = false, AutoEllipsis = true };
        private readonly PinToggle manual = new PinToggle();
        private readonly TextBox pin = new TextBox {
            Visible = false, UseSystemPasswordChar = true, MaxLength = 16,
            ShortcutsEnabled = false, AccessibleName = "Pairing PIN"
        };
        private Action<string> answer;
        private const string choose = "Add a device";
        private const string instructions = "Use the same channel as Linux.";
        private Accessory queued;
        private bool pairing, complete;

        public PairWindow(Func<Control, IRadio> factory) {
            radio = factory(this);
            Text = "Keyway · Windows pairing";
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            BackColor = SystemInformation.HighContrast ? SystemColors.Window : Palette.Paper;
            ForeColor = SystemInformation.HighContrast ? SystemColors.WindowText : Palette.Ink;
            Font = new Font("Segoe UI", 10);
            AutoScaleMode = AutoScaleMode.Dpi;
            AutoScaleDimensions = new SizeF(96, 96);
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(660, 508);
            MinimumSize = new Size(618, 496);

            var banner = new Banner(Font);
            Place(banner, 0, 0, ClientSize.Width, 84);
            banner.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            title.Font = new Font("Segoe UI", 17, FontStyle.Bold);
            title.Text = choose;
            Place(title, 30, 103, 600, 36);
            note.Text = instructions;
            note.ForeColor = status.ForeColor = SystemInformation.HighContrast ? ForeColor : Palette.Muted;
            Place(note, 31, 143, 598, 36);
            title.Anchor = note.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;

            list = new AccessoryList(Font);
            list.SelectedIndexChanged += (s, e) => SelectDevice();
            Place(list, 32, 178, 596, 196);
            list.Anchor = AnchorStyles.Top | AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            Load += (s, e) => list.ItemHeight = (int)Math.Round(52.0 * CurrentAutoScaleDimensions.Height / 96.0);

            summary.Font = new Font("Segoe UI", 12, FontStyle.Bold);
            summary.TextAlign = ContentAlignment.MiddleLeft;
            summary.Padding = new Padding(20, 0, 20, 0);
            summary.BackColor = SystemInformation.HighContrast ? BackColor : Palette.Hover;
            Place(summary, 32, 178, 596, 96);
            summary.Anchor = AnchorStyles.Left | AnchorStyles.Right | AnchorStyles.Top;
            manual.ForeColor = ForeColor;
            manual.BackColor = BackColor;
            Place(manual, 32, 287, 596, 48);
            manual.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            pin.Font = new Font("Segoe UI", 14);
            pin.BackColor = summary.BackColor;
            pin.ForeColor = ForeColor;
            pin.BorderStyle = BorderStyle.FixedSingle;
            Place(pin, 32, 300, 596, 38);
            pin.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            pin.TextChanged += (s, e) => { if (answer != null) pair.Enabled = ValidPin(pin.Text); };
            pin.KeyDown += (s, e) => {
                if (e.KeyCode == Keys.Enter && pair.Enabled) { e.SuppressKeyPress = true; Answer(true); }
                if (e.KeyCode == Keys.Escape) { e.SuppressKeyPress = true; Answer(false); }
            };
            Place(status, 31, 378, 598, 42);
            status.Anchor = AnchorStyles.Bottom | AnchorStyles.Left | AnchorStyles.Right;
            ButtonAt(settings, "Bluetooth settings", 32, 180, false);
            ButtonAt(find, "Find devices", 289, 150, false);
            ButtonAt(pair, "Review pairing", 452, 176, true);
            settings.Anchor = AnchorStyles.Left | AnchorStyles.Bottom;
            pair.Enabled = false;
            find.Click += (s, e) => {
                if (answer != null) Answer(false);
                else if (queued != null) Back();
                else Scan();
            };
            pair.Click += (s, e) => {
                if (answer != null) Answer(true);
                else if (queued == null && !complete) Review();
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
            FormClosed += (s, e) => {
                Answer(false);
                deadline.Dispose(); ready.Dispose(); radio.Dispose();
            };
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
            button.BackColor = primary ? (SystemInformation.HighContrast ? ForeColor : Palette.Gold) : BackColor;
            button.ForeColor = primary ? BackColor : ForeColor;
            button.FlatAppearance.BorderColor = SystemInformation.HighContrast ? ForeColor : primary ? Palette.Gold : Palette.Line;
            if (!SystemInformation.HighContrast) {
                button.FlatAppearance.MouseOverBackColor = primary ? Color.FromArgb(255, 226, 145) : Palette.Hover;
                button.FlatAppearance.MouseDownBackColor = primary ? Palette.Pressed : Palette.Line;
            }
            button.Cursor = Cursors.Hand;
            if (primary) button.Font = new Font(Font, FontStyle.Bold);
            Place(button, x, 435, w, 43);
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
                    status.Text = "Device changed. Review it again.";
                } else pair.Enabled = !ready.Enabled;
                return;
            }
            pair.Enabled = item != null && item.CanPair;
            status.Text = item != null && !item.CanPair ? "This device isn’t ready to pair." : "";
        }

        private void Review() {
            var item = list.Choice;
            if (pairing || item == null || !item.CanPair) return;
            queued = item;
            title.Text = "Pair in Windows?";
            note.Text = "Pairing may replace this channel’s connection and can’t be undone.";
            summary.Text = item.Name + Environment.NewLine + item.Mode + "   ·   " + item.Address;
            summary.Visible = true;
            list.Visible = false;
            manual.Checked = false;
            manual.Visible = true;
            status.Text = "";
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
            manual.Visible = false;
            summary.Visible = false;
            list.Visible = true;
            title.Text = choose;
            note.Text = instructions;
            find.Text = "Search again";
            pair.Text = "Review pairing";
            SelectDevice();
            list.Focus();
        }

        private static bool ValidPin(string value) {
            if (value.Length < 1 || value.Length > 16) return false;
            foreach (char c in value) {
                if (!(c >= '0' && c <= '9' || c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z')) return false;
            }
            return true;
        }

        private void AskPin(Action<string> reply) {
            if (!pairing || answer != null || IsDisposed) { reply(null); return; }
            answer = reply;
            status.Text = "";
            title.Text = "Enter pairing PIN";
            note.Text = "1–16 letters or digits";
            pin.Clear();
            pin.Visible = true;
            find.Text = "Cancel";
            find.Enabled = true;
            pair.Text = "Pair";
            pair.Enabled = false;
            pin.Focus();
        }

        private void Answer(bool submit) {
            if (answer == null || (submit && !ValidPin(pin.Text))) return;
            var reply = answer;
            answer = null;
            string code = submit ? pin.Text : null;
            pin.Clear();
            pin.ClearUndo();
            pin.Visible = false;
            find.Enabled = pair.Enabled = false;
            status.Text = submit ? "Pairing…" : "Canceling…";
            reply(code);
        }

        private void Pair() {
            if (complete) { Close(); return; }
            if (pairing || queued == null || !pair.Enabled || ready.Enabled) return;
            SelectDevice();
            if (queued == null) return;
            var item = queued;
            pairing = true;
            deadline.Stop();
            list.Enabled = find.Enabled = pair.Enabled = settings.Visible = false;
            manual.Visible = false;
            status.Text = manual.Checked ? "Waiting for the device…" : "Complete the Windows prompt.";
            try { radio.Pair(item.Id, manual.Checked ? (PinPrompt)AskPin : null, Result); }
            catch (Exception) { Result(false, "Open Bluetooth settings to finish pairing."); }
        }

        private void Result(bool ok, string message) {
            if (!pairing || IsDisposed) return;
            Answer(false);
            pairing = false;
            settings.Visible = true;
            complete = ok;
            if (!ok) {
                list.Enabled = find.Enabled = true;
                Back();
                list.Items.Clear();
                pair.Enabled = false;
                status.Text = message;
                return;
            }
            title.Text = message;
            note.Text = "Restart in Linux, then sync from Windows.";
            status.Text = "";
            pair.Text = "Done";
            pair.Enabled = true;
            find.Visible = false;
            pair.Focus();
        }
    }
}
