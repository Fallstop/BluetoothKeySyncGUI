using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace KeySync {
    // Match the folded GPUI window. Leave the actual title bar, resizing and
    // system menu to Windows, including its high-contrast and DPI settings.
    sealed class Banner : Control {
        private readonly Bitmap logo = ImageAsset("logo"), key = ImageAsset("windows");
        private readonly Font wordmark;

        public Banner(Font font) {
            DoubleBuffered = true;
            Font = font;
            wordmark = new Font(font.FontFamily, 17f, FontStyle.Bold);
            AccessibleRole = AccessibleRole.StaticText;
            AccessibleName = "Keyway for Windows";
            TabStop = false;
            SetStyle(ControlStyles.ResizeRedraw, true);
        }

        private static Bitmap ImageAsset(string name) {
            using (var stream = typeof(Banner).Assembly.GetManifestResourceStream("KeySync." + name + ".png"))
            using (var image = new Bitmap(stream)) return new Bitmap(image);
        }

        protected override void OnPaint(PaintEventArgs e) {
            if (Height < 2 || Width < 2) return;
            var g = e.Graphics;
            bool contrast = SystemInformation.HighContrast;
            float scale = Height / 84f;
            int U(int px) => (int)Math.Round(px * scale);
            int band = U(74);
            if (!contrast) {
                var bounds = new Rectangle(0, 0, Width, band);
                using (var brush = new LinearGradientBrush(bounds, Palette.Blue, Palette.DeepBlue, 90f))
                    g.FillRectangle(brush, bounds);
                foreach (int x in new[] { U(52), Width - U(88) }) {
                    var hinge = new Rectangle(x, band - U(6), U(36), U(12));
                    using (var brush = new LinearGradientBrush(hinge, Palette.Ink, Palette.Muted, 90f))
                        g.FillRectangle(brush, hinge);
                    using (var pen = new Pen(Palette.Paper, Math.Max(1f, scale * 1.5f))) {
                        g.DrawRectangle(pen, hinge);
                        foreach (int dx in new[] { U(10), U(26) })
                            g.DrawLine(pen, x + dx, hinge.Top, x + dx, hinge.Bottom);
                    }
                }
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.DrawImage(logo, new Rectangle(U(30), U(14), U(46), U(46)));
                g.DrawImage(key, new Rectangle(Width - U(120), U(3), U(92), U(67)));
            }
            var ink = contrast ? SystemColors.WindowText : Color.White;
            int start = contrast ? U(30) : U(83);
            const TextFormatFlags flags = TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine;
            TextRenderer.DrawText(g, "Keyway", wordmark, new Rectangle(start, 0, U(125), band), ink, flags);
        }

        protected override void Dispose(bool disposing) {
            if (disposing) { logo.Dispose(); key.Dispose(); wordmark.Dispose(); }
            base.Dispose(disposing);
        }
    }
}
