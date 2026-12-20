//! Optional native pairing if a saved record cannot be reused.
use crate::radio as bluez;
mod export;

use crate::{Address, Direction};
use gpui::{Context, Div, Stateful, div, prelude::*, px};

use super::{
    Action, Dashboard, Icon, Page, Row,
    controls::{column, heading, row, spacer, strong},
};
use bluez::Event;
pub(super) use bluez::Search;

impl Dashboard {
    pub(super) fn setup_missing(
        &self,
        item: Row,
        body: Stateful<Div>,
        bottom: Div,
        cx: &Context<Self>,
    ) -> (Stateful<Div>, Div) {
        let (title, steps, label, action, direction) = match item {
            Row::Windows(n) => (
                "Add to Linux",
                [
                    "Put the accessory in pairing mode on the same channel.",
                    "Queue the nearby device, then review and apply.",
                    "Approve the Linux prompt. Then sync the new pairing back to Windows.",
                ],
                "Find devices",
                Action::Search(n),
                Direction::ToWindows,
            ),
            Row::Linux(_) => (
                "Add to Windows",
                [
                    "Choose a shared folder for the app, then review and apply.",
                    "Boot Windows, run the app and pair on the same channel.",
                    "Restart into Linux. Keep Windows for this device and sync to Linux.",
                ],
                if export::bundled() { "Save Windows app" } else { "Get Windows app" },
                Action::SaveApp,
                Direction::ToLinux,
            ),
            _ => return (body, bottom),
        };
        let mut body = body.child(strong(title).mb(px(6.)));
        for (i, step) in steps.iter().enumerate() {
            body = body.child(
                row()
                    .items_start()
                    .gap(px(12.))
                    .py(px(5.))
                    .child(self.data((i + 1).to_string()))
                    .child(div().flex_1().text_size(px(14.)).child(*step)),
            );
        }
        let note = if direction == Direction::ToLinux {
            "The Windows app contains no pairing data. You can also pair in Windows Settings."
        } else if self.report.read_only.is_some() {
            "Windows is read-only. Reopen it writable after pairing to finish the sync."
        } else {
            "Pairing can replace the previous bond. Undo covers the later sync only."
        };
        let body = body.child(self.subtle(note).mt(px(12.)).mb(px(16.)));
        (body, bottom.child(self.primary(label, Icon::Right, Some(action), cx)))
    }

    pub(super) fn search_nearby(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(device) = self.report.windows_only.get(n).cloned() else { return };
        let (search, events) = match Search::start(device) {
            Err(e) => {
                self.notice(e);
                return;
            }
            Ok(value) => value,
        };
        self.navigate(Page::Nearby(n));
        self.search_id += 1;
        let generation = self.search_id;
        self.search = Some(search);
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let active = this.update(cx, |this, cx| {
                    if generation != this.search_id || this.page != Page::Nearby(n) {
                        return false;
                    }
                    match event {
                        Event::Results(items) => {
                            if let Some(search) = &mut this.search {
                                search.selected = search.selected.take().filter(|p| items.contains(p));
                                search.items = items;
                            }
                        }
                        Event::Paired => return false,
                        Event::Ended(message) => {
                            this.pending = None;
                            this.navigate(Page::Detail(Row::Windows(n)));
                            this.notice(message);
                        }
                    }
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn choose_peer(&mut self, address: Address) {
        if let Some(search) = &mut self.search {
            search.selected = search.items.iter().find(|p| p.address == address).cloned();
        }
    }

    pub(super) fn pair_nearby(&mut self) {
        let Page::Nearby(n) = self.page else { return };
        let Some(peer) = self.search.as_ref().and_then(|s| s.selected.as_ref()) else { return };
        let source = self.report.windows_only[n].id;
        let mut next = self.extras.clone();
        next.pairings.retain(|req| req.source != source);
        next.pairings.push(crate::tasks::PairRequest {
            source,
            address: peer.address,
            name: Some(peer.name.clone()),
        });
        if let Err(e) = next.validate(&self.report, &self.queue) {
            return self.notice(e);
        }
        self.extras = next;
        self.navigate(Page::Devices);
    }

    pub(super) fn nearby(&self, n: usize, cx: &Context<Self>) -> Div {
        let Some(search) = &self.search else { return column() };
        let device = &self.report.windows_only[n];
        let p = self.palette;
        let mut list = self.list("nearby");
        if search.items.is_empty() {
            list = list.child(
                column()
                    .items_center()
                    .pt(px(72.))
                    .gap(px(14.))
                    .child(Icon::Bluetooth.draw(34., p.ink))
                    .child(strong("Looking for devices…"))
                    .child(self.subtle("Keep the accessory nearby and in pairing mode.")),
            );
        }
        for (i, peer) in search.items.iter().enumerate() {
            let selected = search.selected.as_ref() == Some(peer);
            let name = if peer.name.is_empty() { "Bluetooth device" } else { &peer.name };
            let evidence = if peer.address == device.id.address {
                "Same address"
            } else if peer.same_name {
                "Same name"
            } else {
                "Nearby"
            };
            list = list.child(
                self.hit(("peer", i), name.to_owned(), Action::ChoosePeer(peer.address), cx)
                    .track_focus(&self.rows[i][0])
                    .flex_none()
                    .gap(px(16.))
                    .px(px(14.))
                    .py(px(10.))
                    .mb(px(3.))
                    .border_color(if selected { p.ink } else { p.line })
                    .child(Icon::for_device(None, name).draw(22., p.ink))
                    .child(
                        column()
                            .min_w(px(0.))
                            .flex_1()
                            .child(strong(name.to_owned()).truncate())
                            .child(self.data(peer.address.to_string())),
                    )
                    .child(self.subtle(evidence))
                    .child(Icon::Check.draw(17., if selected { p.ink } else { p.paper })),
            );
        }
        column()
            .flex_1()
            .min_h(px(0.))
            .child(heading(format!("Pair {} in Linux", device.label())).truncate().mt(px(17.)))
            .child(
                self.data(format!(
                    "Windows   {}    Adapter   {}",
                    device.id.address, device.id.adapter
                ))
                .mt(px(6.)),
            )
            .child(
                self.subtle("Select the same accessory and channel. A private address can change.")
                    .my(px(15.)),
            )
            .child(list)
            .child(
                self.bottom()
                    .child(self.text_button("Cancel", Some(Icon::Back), Action::Back, cx))
                    .child(spacer())
                    .child(self.primary(
                        "Queue pairing",
                        Icon::Bluetooth,
                        search.selected.is_some().then_some(Action::Pair),
                        cx,
                    )),
            )
    }
}
