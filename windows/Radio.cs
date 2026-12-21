// All radio changes go through Windows' normal device association workflow.
// Windows provides the normal consent UI. Manual PIN entry is optional.
using System;
using System.Collections.Generic;
using System.Windows.Forms;
using Windows.Devices.Bluetooth;
using Windows.Devices.Enumeration;
using Windows.Foundation;

namespace KeySync {
    sealed class Radio : IRadio {
        private readonly Control view;
        private readonly Dictionary<string, DeviceInformation> found = new Dictionary<string, DeviceInformation>();
        private readonly List<DeviceWatcher> watchers = new List<DeviceWatcher>();
        private IAsyncOperation<DevicePairingResult> pending;
        private DeviceInformationCustomPairing custom;
        private TypedEventHandler<DeviceInformationCustomPairing, DevicePairingRequestedEventArgs> pinHandler;
        private PinRequest pin;
        public event Action<Accessory> Changed;
        public event Action<string> Removed;
        public event Action ScanFailed;

        public Radio(Control view) { this.view = view; }

        // A watcher can deliver queued events after Stop. Check ownership on
        // the UI thread before an event is allowed to touch the current scan.
        private void Post(Action job) {
            try {
                view.BeginInvoke(new Action(() => { if (!view.IsDisposed) job(); }));
            } catch (InvalidOperationException) { /* Window closed. */ }
        }

        private void Forget(string id) {
            if (found.Remove(id)) Removed(id);
        }

        private void Show(DeviceInformation d, string mode) {
            if (d.Pairing.IsPaired) { Forget(d.Id); return; }
            found[d.Id] = d;
            object address;
            d.Properties.TryGetValue("System.Devices.Aep.DeviceAddress", out address);
            Changed(new Accessory(d.Id, d.Name, address as string, mode, d.Pairing.CanPair));
        }

        private void Watch(string selector, string mode) {
            var properties = new[] { "System.Devices.Aep.DeviceAddress", "System.Devices.Aep.CanPair" };
            var watcher = DeviceInformation.CreateWatcher(selector, properties, DeviceInformationKind.AssociationEndpoint);
            watcher.Added += (s, d) => Post(() => {
                if (!watchers.Contains(s)) return;
                try { Show(d, mode); } catch (Exception) { Forget(d.Id); }
            });
            watcher.Updated += (s, delta) => Post(() => {
                DeviceInformation d;
                if (!watchers.Contains(s) || !found.TryGetValue(delta.Id, out d)) return;
                try { d.Update(delta); Show(d, mode); } catch (Exception) { Forget(delta.Id); }
            });
            watcher.Removed += (s, delta) => Post(() => {
                if (watchers.Contains(s)) Forget(delta.Id);
            });
            watcher.Stopped += (s, args) => Post(() => {
                if (watchers.Remove(s) && watchers.Count == 0) ScanFailed();
            });
            watchers.Add(watcher);
            try { watcher.Start(); } catch { watchers.Remove(watcher); throw; }
        }

        public void Scan() {
            Stop();
            found.Clear();
            try { Watch(BluetoothDevice.GetDeviceSelectorFromPairingState(false), "Classic"); }
            catch (Exception) { /* The radio may support only LE. */ }
            try { Watch(BluetoothLEDevice.GetDeviceSelectorFromPairingState(false), "Low Energy"); }
            catch (Exception) { /* Older radios may support only Classic. */ }
            if (watchers.Count == 0) ScanFailed();
        }

        public void Stop() {
            var active = watchers.ToArray();
            watchers.Clear();
            foreach (var watcher in active) {
                try { watcher.Stop(); } catch (Exception) { /* Already stopped. */ }
            }
        }

        private void RequestPin(string id, PinRequest request,
                                DevicePairingRequestedEventArgs args, PinPrompt prompt) {
            if (args.PairingKind != DevicePairingKinds.ProvidePin || args.DeviceInformation.Id != id) return;
            var waiting = args.GetDeferral();
            void Respond(string text) {
                try {
                    if (text != null) args.Accept(text);
                } catch (Exception) { /* Windows canceled the request. */ }
                finally {
                    try { waiting.Complete(); } catch (Exception) { /* Expired. */ }
                }
            }
            if (!request.Begin(Respond)) {
                Respond(null);
                return;
            }
            try {
                view.BeginInvoke(new Action(() => {
                    if (view.IsDisposed || pin != request) request.Dispose();
                    else request.Show(prompt);
                }));
            } catch (InvalidOperationException) { request.Dispose(); }
        }

        private void EndPin() {
            pin?.Dispose();
            pin = null;
            if (custom != null) {
                try { custom.PairingRequested -= pinHandler; } catch (Exception) { /* Closed. */ }
            }
            custom = null;
            pinHandler = null;
        }

        public void Pair(string id, PinPrompt requestPin, Action<bool, string> done) {
            if (pending != null) return;
            Stop();
            const string retry = "Pairing stopped. Check the device and search again.";
            try {
                DeviceInformation d;
                if (!found.TryGetValue(id, out d) || d.Pairing.IsPaired || !d.Pairing.CanPair) {
                    done(false, "This device is no longer available. Search again.");
                    return;
                }
                if (requestPin == null) {
                    pending = d.Pairing.PairAsync();
                } else {
                    custom = d.Pairing.Custom;
                    var request = new PinRequest();
                    pin = request;
                    pinHandler = (s, e) => RequestPin(id, request, e, requestPin);
                    custom.PairingRequested += pinHandler;
                    pending = custom.PairAsync(DevicePairingKinds.ProvidePin);
                }
                pending.Completed = (op, status) => Post(() => {
                    if (pending == null) return;
                    pending = null;
                    EndPin();
                    if (status != AsyncStatus.Completed) { done(false, retry); return; }
                    try {
                        var result = op.GetResults().Status;
                        switch (result) {
                            case DevicePairingResultStatus.Paired:
                                done(true, "Paired in Windows");
                                break;
                            case DevicePairingResultStatus.AlreadyPaired:
                                done(true, "Already paired in Windows");
                                break;
                            case DevicePairingResultStatus.AuthenticationTimeout:
                            case DevicePairingResultStatus.NotReadyToPair:
                                done(false, "Put the device back into pairing mode, then search again.");
                                break;
                            case DevicePairingResultStatus.AccessDenied:
                                done(false, "Windows denied access. Open Bluetooth settings to pair.");
                                break;
                            default:
                                done(false, requestPin == null ? "Windows reported " + result + ". Try again." :
                                    "Check the PIN or try system pairing.");
                                break;
                        }
                    } catch (Exception) { done(false, retry); }
                });
            } catch (Exception) {
                pending = null;
                EndPin();
                done(false, "Open Bluetooth settings to finish pairing this device.");
            }
        }

        public void Dispose() {
            Stop();
            EndPin();
            var job = pending;
            pending = null;
            if (job != null) try { job.Cancel(); } catch (Exception) { /* Already completed. */ }
        }
    }
}
