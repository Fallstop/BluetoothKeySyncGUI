using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace KeySync {
    // Keep checkbox semantics, access keys, focus and the native high-contrast
    // control. Draw the same switch as the Linux pairing screen otherwise.
    sealed class PinToggle : CheckBox {
        public PinToggle() {
            Text = "Enter PIN in Keyway";
            AutoSize = false;
            Cursor = Cursors.Hand;
            Visible = false;
            DoubleBuffered = true;
            SetStyle(ControlStyles.ResizeRedraw, true);
        }

        protected override void OnPaint(PaintEventArgs e) {
            if (SystemInformation.HighContrast) { base.OnPaint(e); return; }
            var g = e.Graphics;
            int h = Height / 2;
            int w = h * 7 / 4;
            int left = Width - w - 2, top = (Height - h) / 2;
            int gap = Math.Max(2, h / 7);
            var bounds = new Rectangle(0, 0, left - 2 * gap, Height);
            TextRenderer.DrawText(g, Text, Font, bounds, ForeColor,
                TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using (var track = new SolidBrush(Checked ? Palette.Blue : Palette.Line)) {
                g.FillRectangle(track, left + h / 2, top, w - h, h);
                g.FillEllipse(track, left, top, h, h);
                g.FillEllipse(track, left + w - h, top, h, h);
            }
            int x = Checked ? left + w - h : left;
            g.FillEllipse(Brushes.White, x + gap, top + gap, h - 2 * gap, h - 2 * gap);
            if (Focused && ShowFocusCues)
                ControlPaint.DrawFocusRectangle(g, ClientRectangle, ForeColor, BackColor);
        }
    }
}
