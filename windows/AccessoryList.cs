using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace KeySync {
    // Keep the native single-selection list for keyboard and screen reader
    // navigation. Only its rows are drawn here.
    sealed class AccessoryList : ListBox {
        private readonly Font bold, detail;

        public AccessoryList(Font font) {
            Font = font;
            bold = new Font(font, FontStyle.Bold);
            detail = new Font(font.FontFamily, 9f);
            DrawMode = DrawMode.OwnerDrawFixed;
            SelectionMode = SelectionMode.One;
            IntegralHeight = false;
            BorderStyle = BorderStyle.None;
            BackColor = SystemInformation.HighContrast ? SystemColors.Window : Palette.Paper;
            ForeColor = SystemInformation.HighContrast ? SystemColors.WindowText : Palette.Ink;
            AccessibleName = "Nearby Bluetooth devices";
            ItemHeight = 52;
        }

        public Accessory Choice { get { return SelectedItem as Accessory; } }

        private int IndexOf(string id) {
            for (int i = 0; i < Items.Count; ++i) {
                if (((Accessory)Items[i]).Id == id) return i;
            }
            return -1;
        }

        public void Change(Accessory item) {
            int index = IndexOf(item.Id);
            if (index < 0) Items.Add(item);
            else {
                bool selected = SelectedIndex == index;
                Items[index] = item;
                if (selected) SelectedIndex = index;
            }
        }

        public void Forget(string id) {
            int index = IndexOf(id);
            if (index < 0) return;
            if (SelectedIndex == index) ClearSelected();
            Items.RemoveAt(index);
        }

        protected override void OnDrawItem(DrawItemEventArgs e) {
            if (e.Index < 0 || e.Index >= Items.Count) return;
            var item = (Accessory)Items[e.Index];
            var g = e.Graphics;
            var row = e.Bounds;
            bool selected = SelectedIndex == e.Index;
            bool contrast = SystemInformation.HighContrast;
            Color paper = contrast ? (selected ? SystemColors.Highlight : SystemColors.Window)
                : selected ? Palette.Hover : BackColor;
            Color ink = contrast ? (selected ? SystemColors.HighlightText : SystemColors.WindowText) : ForeColor;
            Color subtle = contrast ? ink : Palette.Muted;
            using (var brush = new SolidBrush(paper)) g.FillRectangle(brush, row);
            using (var pen = new Pen(contrast ? ink : Palette.Line)) g.DrawLine(pen, row.Left, row.Top, row.Right, row.Top);
            int unit = Math.Max(4, row.Height / 10);
            var radio = new Rectangle(row.Left + 3 * unit, row.Top + (row.Height - 4 * unit) / 2, 4 * unit, 4 * unit);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            Color indicator = selected && !contrast ? Palette.Gold : selected ? ink : subtle;
            using (var pen = new Pen(indicator, unit * 0.28f)) g.DrawEllipse(pen, radio);
            if (selected) {
                radio.Inflate(-unit, -unit);
                using (var brush = new SolidBrush(indicator)) g.FillEllipse(brush, radio);
            }
            int x = row.Left + 10 * unit;
            int right = row.Right - unit * 3;
            int space = Math.Min(39 * unit, (right - x) / 2);
            var label = new Rectangle(x, row.Top + unit, right - x - space, row.Height / 2);
            var sub = new Rectangle(x, row.Top + row.Height / 2 - unit, right - x - space, row.Height / 2);
            var address = new Rectangle(right - space, row.Top, space, row.Height);
            const TextFormatFlags style = TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis |
                TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine;
            TextRenderer.DrawText(g, item.Name, bold, label, ink, style);
            TextRenderer.DrawText(g, item.Mode, detail, sub, subtle, style);
            TextRenderer.DrawText(g, item.Address, detail, address, subtle, style | TextFormatFlags.Right);
            if (Focused && selected) e.DrawFocusRectangle();
        }

        protected override void Dispose(bool disposing) {
            if (disposing) { bold.Dispose(); detail.Dispose(); }
            base.Dispose(disposing);
        }
    }
}
