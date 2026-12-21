using System;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;

namespace KeySync {
    // CI only. Open the synthetic fixtures as private, read-only
    // application hives. Never open the machine's registry or scan for files.
    static class RegistryTests {
        [DllImport("advapi32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern int RegLoadAppKeyW(string path, out SafeRegistryHandle handle,
                                        int access, int options, int reserved);

        static void Check(bool valid, string image) {
            if (!valid) throw new InvalidDataException("Unexpected registry layout in " + image);
        }

        public static void Run() {
            const int KeyRead = 0x20019, ProcessAppKey = 1;
            const string Parameters = @"ControlSet003\Services\BTHPORT\Parameters";
            foreach (string image in new [] { "before", "added", "preferences", "corrected", "removed", "recreated" }) {
                string path = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "fixtures", image);
                Check(File.Exists(path), image);
                SafeRegistryHandle handle;
                int status = RegLoadAppKeyW(path, out handle, KeyRead, ProcessAppKey, 0);
                if (status != 0) throw new Win32Exception(status, "Could not load " + image);
                using (handle)
                using (var root = RegistryKey.FromHandle(handle))
                using (var select = root.OpenSubKey("Select"))
                using (var radio = root.OpenSubKey(Parameters + @"\Keys\021020304050"))
                using (var le = radio.OpenSubKey("C2B034170002"))
                using (var name = root.OpenSubKey(Parameters + @"\Devices\C2B034170005")) {
                    Check(Equals(select.GetValue("Current"), 3), image);
                    var classic = radio.GetValue("C2B034170005");
                    Check(image == "before" ? classic == null :
                          classic is byte[] key && key.Length == 16, image);
                    if (image != "before") Check(name.GetValue("Name") is byte[], image);
                    bool original = image != "removed" && image != "corrected";
                    Check((radio.GetValue("C2B034170002") != null) == original, image);
                    Check((le != null) == original, image);
                    if (image == "corrected") {
                        using (var peer = radio.OpenSubKey("C2B034170016"))
                        using (var old = root.OpenSubKey(Parameters + @"\Devices\C2B034170002"))
                        using (var cache = root.OpenSubKey(Parameters + @"\Devices\C2B034170016")) {
                            Check(radio.GetValue("C2B034170016") != null, image);
                            Check(peer != null && old == null && cache != null, image);
                            Check(Equals(cache.GetValue("LEAddressType"), 0), image);
                            Check(Equals(cache.GetValue("FriendlyName"), "Studio \U0001F3A7"), image);
                        }
                    }
                    if (image == "preferences") {
                        using (var device = root.OpenSubKey(Parameters + @"\Devices\C2B034170002")) {
                            Check(device != null, image);
                            Check(device.GetValue("Name") is byte[] stereo &&
                                System.Text.Encoding.UTF8.GetString(stereo).TrimEnd('\0') == "Stereo \U0001F3A7", image);
                            Check(device.GetValue("LEName") is byte[] display &&
                                System.Text.Encoding.UTF8.GetString(display).TrimEnd('\0') == "Desktop LE", image);
                            Check(Equals(device.GetValue("COD"), 0x240414), image);
                            Check(Equals(device.GetValue("LEAppearance"), 0x0341), image);
                        }
                    }
                    if (le != null) {
                        Check(Equals(le.GetValue("KeyLength"), 16), image);
                        Check(le.GetValue("LTK") is byte[] ltk && ltk.Length == 16, image);
                    }
                }
            }
        }
    }
}
