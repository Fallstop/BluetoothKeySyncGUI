//! Optional native pairing if a saved record cannot be reused.
use crate::radio as bluez;
mod export;

use super::scroll::FocusList;
use crate::{Address, Direction};
use gpui::{Context, Div, Role, Toggled, Window, div, prelude::*, px};

use super::{
    Action, Dashboard, Icon, Page, Row,
    controls::{column, heading, row, spacer, strong},
};
use bluez::Event;
pub(super) use bluez::Search;

pub(super) struct Pin {
    request: bluez::Prompt,
    pub input: super::masked::Masked,
    focus: bool,
}

impl Pin {
    pub fn active(&self) -> bool {
        self.request.active()
    }
    pub fn new(request: bluez::Prompt, cx: &Context<Dashboard>) -> Self {
        Self { request, input: super::masked::Masked::new(cx), focus: true }
    }
}

impl Dashboard {
    pub(super) fn pin_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(pin) = &mut self.pin else { return column() };
        if std::mem::take(&mut pin.focus) {
            window.focus(&pin.input.focus, cx);
        }
        let focused = pin.input.focus.is_focused(window);
        let ready = pin.request.accepts(pin.input.field.text()) && pin.input.field.marked.is_none();
        let title = if pin.request.numeric { "Enter passkey" } else { "Enter pairing PIN" };
        let name = pin.request.name.clone();
        let peer = pin.request.peer.to_string();
        let hint = pin.request.hint();
        let p = self.palette;
        column()
            .flex_1()
            .min_h(px(0.))
            .child(
                column()
                    .flex_1()
                    .justify_center()
                    .gap(px(12.))
                    .child(
                        row()
                            .gap(px(12.))
                            .child(self.art.hardware(Icon::for_device(None, &name), 42., p.accent))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .when(!name.is_empty(), |el| el.child(strong(name).truncate()))
                                    .child(self.data(peer)),
                            ),
                    )
                    .child(
                        row()
                            .gap(px(12.))
                            .mt(px(10.))
                            .child(heading(title))
                            .child(spacer())
                            .child(self.subtle(hint)),
                    )
                    .child(
                        row()
                            .h(px(52.))
                            .px(px(15.))
                            .border_1()
                            .bg(p.tile)
                            .border_color(if focused { p.accent } else { p.line })
                            .rounded(px(12.))
                            .gap(px(12.))
                            .child(Icon::Lock.draw(18., p.muted))
                            .child(self.secret_input(title, window, cx)),
                    ),
            )
            .child(
                self.bottom()
                    .child(self.text_button("Cancel", Some(Icon::Close), Action::Back, cx))
                    .child(self.primary(
                        "Pair",
                        Icon::Bluetooth,
                        ready.then_some(Action::SubmitPin),
                        cx,
                    )),
            )
    }

    pub(super) fn answer_pin(&mut self, submit: bool, window: &mut Window, cx: &mut Context<Self>) {
        if submit
            && self.pin.as_ref().is_none_or(|pin| {
                pin.input.field.marked.is_some() || !pin.request.accepts(pin.input.field.text())
            })
        {
            return;
        }
        if let Some(pin) = self.pin.take()
            && submit
        {
            pin.request.respond(pin.input.field.into_pin());
        }
        self.info = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn setup_missing<'a>(
        &self,
        item: Row,
        body: FocusList<'a>,
        bottom: Div,
        cx: &Context<Self>,
    ) -> (FocusList<'a>, Div) {
        let (title, steps, label, action, direction) = match item {
            Row::Windows(n) => (
                "Add to Linux",
                [
                    "Use the same channel and start pairing mode.",
                    "Select the device, review and apply.",
                    "Approve pairing, then sync from Linux to Windows.",
                ],
                "Find devices",
                Action::Search(n),
                Direction::ToWindows,
            ),
            Row::Linux(_) => (
                "Add to Windows",
                [
                    "Save the app to a shared folder.",
                    "Run it in Windows and pair on the same channel.",
                    "Restart in Linux and sync from Windows.",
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
                    .child(
                        row()
                            .size(px(21.))
                            .flex_none()
                            .justify_center()
                            .rounded_full()
                            .bg(self.palette.tint)
                            .child(
                                strong((i + 1).to_string())
                                    .text_size(px(12.))
                                    .text_color(self.palette.accent),
                            ),
                    )
                    .child(div().flex_1().text_size(px(14.)).child(*step)),
            );
        }
        let note = if direction == Direction::ToLinux {
            "The Windows app contains no pairing data."
        } else if self.report.read_only.is_some() {
            "Enable Windows changes after pairing to finish the sync."
        } else {
            "Pairing can replace the old bond. Undo covers only the sync."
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
                        Event::Paired | Event::Pin(_) => return false,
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
            manual_pin: self.manual_pin,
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
        let mut list = self.focus_list(self.list("nearby"), cx);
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
                    .flex_none()
                    .gap(px(16.))
                    .px(px(14.))
                    .py(px(10.))
                    .mb(px(3.))
                    .role(Role::RadioButton)
                    .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                    .bg(if selected { p.tint } else { p.tile })
                    .border_color(if selected { p.accent } else { p.line })
                    .child(self.art.hardware(Icon::for_device(None, name), 39., p.accent))
                    .child(
                        column()
                            .min_w(px(0.))
                            .flex_1()
                            .child(strong(name.to_owned()).truncate())
                            .child(self.data(peer.address.to_string())),
                    )
                    .child(self.subtle(evidence))
                    .child(self.checkbox(i, selected)),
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
                self.subtle("Check the accessory and channel. Private addresses can change.")
                    .my(px(15.)),
            )
            .child(list)
            .child(
                self.hit("manual-pin", "Enter a pairing PIN in Keyway", Action::ManualPin, cx)
                    .role(Role::Switch)
                    .aria_toggled(if self.manual_pin { Toggled::True } else { Toggled::False })
                    .flex_none()
                    .h(px(48.))
                    .gap(px(10.))
                    .px(px(6.))
                    .child(Icon::Lock.draw(16., p.muted))
                    .child(strong("Enter PIN in Keyway").text_size(px(14.)))
                    .child(spacer())
                    .child(self.toggle("manual-pin-switch", self.manual_pin)),
            )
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
