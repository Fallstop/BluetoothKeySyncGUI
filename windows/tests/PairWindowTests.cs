using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace KeySync {
    // Compile alongside the real client. Only the radio is substituted.
    sealed class PairWindowTests : IRadio {
        public event Action<Accessory> Changed;
        public event Action<string> Removed;
        public event Action ScanFailed;
        public int scans, attempts;
        public Action<bool, string> complete;
        public bool disposed;
        public void Dispose() { disposed = true; }
        public void Stop() { }
        public void Scan() {
            if (++scans == 1) { ScanFailed(); return; }
            Changed(new Accessory("A", "Keychron K2", "02:20:30:40:50:61", "Classic", true));
            Changed(new Accessory("B", "Travel mouse", "C2:20:30:40:50:62", "Low Energy", false));
        }
        public void Pair(string id, Action<bool, string> done) {
            Check(id == "A");
            ++attempts;
            complete = done;
        }
        static void Check(bool condition) {
            if (!condition) throw new Exception("Unexpected Windows pairing state.");
        }
        // Kept separate so Mono never JITs a WinRT reference. On a Windows
        // runner, validate the actual API projections without starting a scan.
        [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
        static void WindowsSelectors() {
            string classic = Windows.Devices.Bluetooth.BluetoothDevice.GetDeviceSelectorFromPairingState(false);
            string le = Windows.Devices.Bluetooth.BluetoothLEDevice.GetDeviceSelectorFromPairingState(false);
            Check(!String.IsNullOrEmpty(classic) && !String.IsNullOrEmpty(le) && classic != le);
            Console.WriteLine("Windows Classic and Low Energy selectors loaded.");
        }
        static void Ready(Button pair) {
            var clock = System.Diagnostics.Stopwatch.StartNew();
            while (!pair.Enabled && clock.ElapsedMilliseconds < SystemInformation.DoubleClickTime + 3000) {
                Application.DoEvents();
                System.Threading.Thread.Sleep(10);
            }
            Check(pair.Enabled && pair.Text == "Apply pairing");
        }
        static void Capture(Form view, string output) {
            if (String.IsNullOrEmpty(output)) return;
            view.Refresh();
            Application.DoEvents();
            using (var bitmap = new Bitmap(view.ClientSize.Width, view.ClientSize.Height))
            using (var graphics = Graphics.FromImage(bitmap)) {
                graphics.CopyFromScreen(view.PointToScreen(Point.Empty), Point.Empty, view.ClientSize);
                bitmap.Save(output, System.Drawing.Imaging.ImageFormat.Png);
            }
        }
        [STAThread] static void Main() {
            Application.ThreadException += (s, e) => throw e.Exception;
            if (Environment.OSVersion.Platform == PlatformID.Win32NT) {
                RegistryTests.Run();
                WindowsSelectors();
            }
            Application.EnableVisualStyles();
            var fake = new PairWindowTests();
            var view = new PairWindow(control => fake);
            view.Show();
            Application.DoEvents();
            var list = view.Controls.OfType<AccessoryList>().Single();
            var buttons = view.Controls.OfType<Button>();
            var scan = buttons.Single(b => b.Text == "Find devices");
            var pair = buttons.Single(b => b.Text == "Review pairing");
            if (!SystemInformation.HighContrast) {
                Check(view.BackColor.GetBrightness() < 0.1f && view.ForeColor.GetBrightness() > 0.9f);
                Check(list.BackColor == view.BackColor && list.ForeColor == view.ForeColor);
                Check(scan.BackColor == view.BackColor && scan.ForeColor == view.ForeColor);
            }
            Check(!pair.Enabled && list.Items.Count == 0);
            scan.PerformClick();
            Check(scan.Enabled && !pair.Enabled);
            scan.PerformClick();
            Check(!pair.Enabled && list.Items.Count == 2);
            list.SelectedIndex = 1;
            Check(!pair.Enabled);
            fake.Removed("B");
            Check(!pair.Enabled && list.Items.Count == 1);
            fake.Changed(new Accessory("A", "Keychron K2\u202E", "02:20:30:40:50:61", "Classic", true));
            Check(list.Items.Count == 1 && ((Accessory)list.Items[0]).Name == "Keychron K2");
            list.SelectedIndex = 0;
            Check(pair.Enabled && fake.attempts == 0);
            Check(pair.BackColor == view.ForeColor && pair.ForeColor == view.BackColor);
            fake.Changed(new Accessory("A", "Keychron K2", "02:20:30:40:50:61", "Classic", false));
            Check(!pair.Enabled && list.Choice != null);
            fake.Changed(new Accessory("A", "Keychron K2", "02:20:30:40:50:61", "Classic", true));
            Check(pair.Enabled);
            fake.Removed("A");
            Check(!pair.Enabled && list.Choice == null);
            scan.PerformClick();
            Check(!pair.Enabled && list.Choice == null);
            list.SelectedIndex = 0;
            string output = Environment.GetEnvironmentVariable("BKS_CAPTURE");
            if (!String.IsNullOrEmpty(output)) {
                fake.Changed(new Accessory("B", "Travel mouse", "C2:20:30:40:50:62", "Low Energy", true));
                Capture(view, output);
            }
            pair.PerformClick();
            pair.PerformClick();
            Check(fake.attempts == 0 && !pair.Enabled && !list.Visible && scan.Text == "Back");
            scan.PerformClick();
            Check(list.Visible && pair.Enabled && list.SelectedIndex == 0);
            pair.PerformClick();
            fake.Removed("A");
            Check(list.Visible && !pair.Enabled && fake.attempts == 0);
            scan.PerformClick();
            list.SelectedIndex = 0;
            pair.PerformClick();
            Ready(pair);
            Capture(view, Environment.GetEnvironmentVariable("BKS_REVIEW_CAPTURE"));
            Check(fake.attempts == 0);
            pair.PerformClick();
            pair.PerformClick();
            Check(fake.attempts == 1 && !list.Enabled && !scan.Enabled);
            fake.complete(false, "Canceled");
            Check(list.Enabled && scan.Enabled && !pair.Enabled && list.Items.Count == 0);
            scan.PerformClick();
            list.SelectedIndex = 0;
            pair.PerformClick();
            Ready(pair);
            pair.PerformClick();
            fake.complete(true, "Paired in Windows");
            Check(fake.attempts == 2 && !scan.Visible && pair.Text == "Done");
            pair.PerformClick();
            Application.DoEvents();
            Check(fake.disposed);
            Console.WriteLine("Windows form passed discovery, unavailable, removal, review, cancellation, consent and completion checks.");
        }
    }
}
