//! The header and Back use the same hierarchy. A detail page belongs to its
//! actual comparison row, even if the editor is showing the other OS.
use gpui::{AnyElement, Context, Div, MouseButton, Role, prelude::*, px, rgb};

use super::{
    Action, Dashboard, Icon, Page, Row,
    chrome::grip,
    controls::{Tip, row, strong},
    theme::BLUE,
};

impl Page {
    fn parent(self, has_receipt: bool, connected: bool) -> Option<Self> {
        use Page::*;
        Some(match self {
            Drives => return None,
            Unlock | Devices => Drives,
            Advanced(item) | Manual(item) | Configuration(Some(item)) => Detail(item),
            Nearby(index) => Detail(Row::Windows(index)),
            Undo if has_receipt => Complete,
            Complete if !connected => Drives,
            Detail(_) | Configuration(None) | Review | Undo | Complete => Devices,
        })
    }
}

#[derive(Clone, Copy)]
enum Position {
    Parent(Action),
    Current,
    Upcoming,
}

impl Dashboard {
    pub(super) fn parent_page(&self, page: Page) -> Option<Page> {
        page.parent(self.receipt.is_some(), self.session.is_some() || self.pending.is_some())
    }

    pub(super) fn ancestors(&self) -> impl Iterator<Item = Page> + '_ {
        std::iter::successors(self.parent_page(self.page), |&page| self.parent_page(page))
    }

    fn crumb_label(&self, page: Option<Page>) -> (String, Icon) {
        use Page::*;
        let (label, icon) = match page {
            Some(Drives) => ("Drive", Icon::Drive),
            Some(Unlock) => ("Unlock", Icon::Lock),
            Some(Devices) => ("Devices", Icon::Bluetooth),
            Some(Detail(item)) => {
                let device = self.entry(item).0;
                let label = device.label();
                let icon = Icon::for_device(device.icon.as_deref(), &device.name);
                return (label, icon);
            }
            Some(Advanced(_)) => ("Settings", Icon::Adjust),
            Some(Configuration(_)) if self.config.as_ref().is_some_and(|s| s.importing()) => {
                ("Import", Icon::Import)
            }
            Some(Configuration(_)) => ("Export", Icon::Export),
            Some(Manual(_)) => ("Pairing", Icon::Bluetooth),
            Some(Nearby(_)) => ("Nearby", Icon::Search),
            Some(Review) => ("Review", Icon::Check),
            Some(Undo) => ("Undo", Icon::Undo),
            Some(Complete) => ("Result", Icon::CircleCheck),
            None => ("Help", Icon::Help),
        };
        (label.into(), icon)
    }

    fn crumb(
        &self,
        index: usize,
        page: Option<Page>,
        position: Position,
        cx: &Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let folded = self.layout.folded;
        let small = self.compact || folded;
        let (name, icon) = self.crumb_label(page);
        let flexible = matches!(page, Some(Page::Detail(_)));
        let current = matches!(position, Position::Current);
        let link = match position {
            Position::Parent(action) if self.pending.is_none() => Some(action),
            _ => None,
        };
        let ink = if folded {
            gpui::white()
        } else if current {
            p.ink
        } else if link.is_some() {
            p.accent
        } else {
            p.muted
        };
        let numbered = matches!(page, Some(Page::Drives | Page::Devices | Page::Review));
        let mut content = row().min_w(px(0.)).gap(px(5.)).text_color(ink);
        if numbered && !folded && (!small || current || matches!(position, Position::Upcoming)) {
            let dot = row().flex_none().justify_center().size(px(20.)).rounded_full().bg(if current {
                rgb(BLUE).into()
            } else if link.is_some() {
                p.tint
            } else {
                p.hover
            });
            content = content.child(if matches!(position, Position::Parent(_)) {
                dot.child(Icon::Check.draw(13., ink))
            } else {
                dot.text_color(if current { gpui::white() } else { ink })
                    .child(strong((index + 1).to_string()).text_size(px(11.)))
            });
        } else if !small && !numbered {
            content = content.child(icon.draw(16., ink).flex_none());
        }
        content = content.child(strong(name.clone()).text_size(px(13.)).truncate());
        let pad = px(if small { 4. } else { 7. });
        if let Some(action) = link {
            let description = format!("Back to {name}");
            let hover = if folded { ink.opacity(0.14) } else { p.tint };
            self.button(("breadcrumb", index), description.clone(), action, cx)
                .when(!flexible, |el| el.flex_none())
                .min_w(px(0.))
                .h(px(32.))
                .px(pad)
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(ink.opacity(0.19)))
                .focus_visible(move |s| s.border_color(ink))
                .tooltip(move |_, cx| cx.new(|_| Tip(description.clone().into())).into())
                // The remainder of the title bar is still a window move grip.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content)
                .into_any_element()
        } else {
            let label = content
                .px(pad)
                .when(current && folded, |el| el.rounded(px(7.)).h(px(26.)).bg(ink.opacity(0.14)));
            if flexible {
                label
                    .id("current-device")
                    .tooltip(move |_, cx| cx.new(|_| Tip(name.clone().into())).into())
                    .into_any_element()
            } else {
                label.flex_none().into_any_element()
            }
        }
    }

    pub(super) fn breadcrumbs(&self, cx: &Context<Self>) -> Div {
        let folded = self.layout.folded;
        let mut trail = Vec::with_capacity(4);
        if self.help {
            trail.push((Some(self.page), Position::Parent(Action::Back)));
            trail.push((None, Position::Current));
        } else {
            trail.extend(
                self.ancestors().map(|page| (Some(page), Position::Parent(Action::Breadcrumb(page)))),
            );
            trail.reverse();
            trail.push((Some(self.page), Position::Current));
            if !folded && matches!(self.page, Page::Drives | Page::Devices) {
                if self.page == Page::Drives {
                    trail.push((Some(Page::Devices), Position::Upcoming));
                }
                trail.push((Some(Page::Review), Position::Upcoming));
            }
        }
        let mut path = row()
            .id("breadcrumbs")
            .role(Role::Navigation)
            .aria_label("Breadcrumbs")
            .min_w(px(0.))
            .flex_1()
            .h_full();
        let separator = if folded { gpui::white().opacity(0.7) } else { self.palette.muted };
        for (index, (page, position)) in trail.into_iter().enumerate() {
            if index > 0 {
                path = path.child(Icon::More.draw(13., separator).flex_none());
            }
            path = path.child(self.crumb(index, page, position, cx));
        }
        grip(row().flex_1().min_w(px(0.)).h_full().child(path))
    }
}

#[cfg(test)]
mod tests {
    use super::{Page::*, Row};

    #[test]
    fn nested_pages_keep_the_exact_device_row() {
        for item in [Row::Pair(2), Row::Suggested(3), Row::Windows(4), Row::Linux(5)] {
            for page in [Advanced(item), Manual(item), Configuration(Some(item))] {
                assert_eq!(page.parent(false, true), Some(Detail(item)));
            }
            assert_eq!(Detail(item).parent(false, true), Some(Devices));
        }
        assert_eq!(Nearby(4).parent(false, true), Some(Detail(Row::Windows(4))));
        assert_eq!(Configuration(None).parent(false, true), Some(Devices));
    }

    #[test]
    fn navigation_only_offers_reachable_pages() {
        assert_eq!(Undo.parent(true, true), Some(Complete));
        assert_eq!(Undo.parent(false, true), Some(Devices));
        assert_eq!(Complete.parent(true, false), Some(Drives));
        assert_eq!(Complete.parent(true, true), Some(Devices));
        assert_eq!(Review.parent(false, true), Some(Devices));
        assert_eq!(Devices.parent(false, true), Some(Drives));
        assert_eq!(Unlock.parent(false, false), Some(Drives));
        assert_eq!(Drives.parent(false, false), None);
    }
}
