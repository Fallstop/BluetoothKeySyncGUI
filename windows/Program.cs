using System;
using System.Linq;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("Keyway")]
[assembly: AssemblyDescription("Pair an accessory in Windows")]
[assembly: AssemblyVersion("0.6.0.0")]

namespace KeySync {
    sealed class Accessory {
        public readonly string Id, Name, Address, Mode;
        public readonly bool CanPair;

        public Accessory(string id, string name, string address, string mode, bool canPair) {
            Id = id;
            Name = Display(name, "Bluetooth device");
            Address = Display(address, "Address unavailable");
            Mode = mode;
            CanPair = canPair;
        }
        public override string ToString() {
            return Name + ", " + Mode + ", " + Address;
        }

        private static string Display(string input, string fallback) {
            string label = new string((input ?? "").Where(c => !Char.IsControl(c) &&
                !(c >= '\u202a' && c <= '\u202e') && !(c >= '\u2066' && c <= '\u2069')).Take(96).ToArray()).Trim();
            return label.Length == 0 ? fallback : label;
        }
    }

    // Returning null cancels the current request. The code lives only in
    // the pairing dialog and the Windows event that requested it.
    delegate void PinPrompt(Action<string> reply);

    interface IRadio : IDisposable {
        event Action<Accessory> Changed;
        event Action<string> Removed;
        event Action ScanFailed;
        void Scan();
        void Stop();
        void Pair(string id, PinPrompt requestPin, Action<bool, string> done);
    }

    static class Program {
        [STAThread]
        static void Main() {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            try {
                Application.Run(new PairWindow(view => new Radio(view)));
            } catch (Exception) {
                MessageBox.Show("Open Settings → Bluetooth & devices → Add device. Pair there, then restart into Linux and keep Windows.",
                    "Keyway", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
        }
    }
}
