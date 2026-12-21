using System;

namespace KeySync {
    // PairingRequested runs on a Windows callback thread. Closing the window
    // can race the first event, even before the dialog reaches BeginInvoke.
    // Give each pairing attempt one reply slot, and release it exactly once.
    sealed class PinRequest : IDisposable {
        private readonly object gate = new object();
        private bool closed;
        private Action<string> reply;

        public bool Begin(Action<string> respond) {
            lock (gate) {
                if (closed || reply != null) return false;
                reply = respond;
                return true;
            }
        }

        public void Show(PinPrompt prompt) {
            lock (gate) {
                if (closed || reply == null) return;
            }
            prompt(Finish);
        }

        private void Finish(string value) {
            Action<string> callback;
            lock (gate) {
                closed = true;
                callback = reply;
                reply = null;
            }
            callback?.Invoke(value);
        }

        public void Dispose() { Finish(null); }
    }
}
