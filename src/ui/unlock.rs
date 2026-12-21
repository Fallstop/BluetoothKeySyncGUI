//! BitLocker credentials exist only while the user is unlocking a drive.
use super::{
    Action, Busy, Dashboard, Icon, Page,
    controls::{column, heading, row, spacer, strong},
    masked::Masked,
};
use crate::PendingUnlock;
use gpui::{Context, Div, Window, prelude::*, px};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Recovery {
    Personal,
    Organization,
    Help,
}

impl Recovery {
    // Only fixed Microsoft destinations. No device or credential data is sent.
    pub(super) fn url(self) -> &'static str {
        match self {
            Self::Personal => "https://aka.ms/myrecoverykey",
            Self::Organization => "https://aka.ms/aadrecoverykey",
            Self::Help => {
                "https://support.microsoft.com/en-us/windows/security/encryption/find-your-bitlocker-recovery-key"
            }
        }
    }
}

pub(super) struct Unlock {
    challenge: PendingUnlock,
    expiry: Option<gpui::Task<()>>,
    pub input: Masked,
}

impl Unlock {
    pub(super) fn new(challenge: PendingUnlock, cx: &Context<Dashboard>) -> Self {
        Self { challenge, expiry: None, input: Masked::new(cx) }
    }
}

impl Dashboard {
    pub(super) fn unlock_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(form) = self.unlock.as_mut() else { return column() };
        if form.expiry.is_none() {
            window.focus(&form.input.focus, cx);
            form.expiry = Some(cx.spawn_in(window, async |this, cx| {
                cx.background_executor().timer(PendingUnlock::IDLE_TIMEOUT).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.navigate(Page::Drives);
                    this.notice("Linux access expired. Choose Unlock & compare to try again.");
                    window.focus(&this.focus, cx);
                    cx.notify();
                });
            }));
        }
        let focus = form.input.focus.clone();
        let focused = focus.is_focused(window);
        let retry = form.challenge.retry;
        let field = &form.input.field;
        let format = field.needs_grouping().then_some(field.verbatim);
        let n = field.len();
        let ready = n > 0 && field.marked.is_none();

        let p = self.palette;
        let input = self.secret_input("BitLocker password or recovery key", window, cx);
        let name = self
            .chosen
            .and_then(|i| self.drives.get(i))
            .map(|d| format!("{}  ·  {}", d.title(), d.location()))
            .unwrap_or_default();
        let link = |label, destination| {
            self.text_button(label, None, Action::RecoveryHelp(destination), cx)
                .child(Icon::External.draw(14., p.muted))
        };
        let body = self
            .focus_list(self.list("unlock").pt(px(if self.compact { 6. } else { 40. })), cx)
            .child(
                row()
                    .flex_none()
                    .gap(px(16.))
                    .child(self.art.hardware(
                        Icon::Lock,
                        if self.compact { 50. } else { 72. },
                        p.accent,
                    ))
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                heading("Unlock BitLocker")
                                    .when(self.compact, |el| el.text_size(px(23.))),
                            )
                            .child(self.subtle(name).mt(px(3.)).truncate()),
                    ),
            )
            .child(
                strong("Password or 48-digit recovery key")
                    .mt(px(if self.compact { 14. } else { 32. }))
                    .text_size(px(14.)),
            )
            .child(
                row()
                    .h(px(52.))
                    .flex_none()
                    .gap(px(8.))
                    .mt(px(9.))
                    .pl(px(15.))
                    .pr(px(7.))
                    .border_1()
                    .bg(p.tile)
                    .border_color(if focused { p.accent } else { p.line })
                    .rounded(px(12.))
                    .child(input)
                    .child(self.text_button("Paste", None, Action::PasteUnlock, cx)),
            )
            .when_some(format, |el, verbatim| {
                el.child(
                    row()
                        .mt(px(4.))
                        .flex_none()
                        .gap(px(6.))
                        .child(self.subtle(if verbatim {
                            "Using password as typed"
                        } else {
                            "48-digit recovery key"
                        }))
                        .child(self.text_button(
                            if verbatim { "Use as recovery key" } else { "Use as password" },
                            Some(Icon::Swap),
                            Action::ToggleUnlockFormat,
                            cx,
                        )),
                )
            })
            .when(format.is_none(), |el| {
                el.child(
                    self.subtle(if retry {
                        "Unlock failed. Check the password or recovery key."
                    } else {
                        "Keyway doesn’t save your key."
                    })
                    .when(retry, |el| el.text_color(p.danger))
                    .mt(px(10.)),
                )
            })
            .child(
                column()
                    .flex_none()
                    .rounded(px(14.))
                    .bg(p.hover)
                    .mt(px(if self.compact { 14. } else { 34. }))
                    .px(px(15.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .child(strong("Find your recovery key").text_size(px(14.)))
                    .child(
                        row()
                            .flex_none()
                            .flex_wrap()
                            .mt(px(4.))
                            .ml(px(-9.))
                            .child(link("Microsoft account", Recovery::Personal))
                            .child(link("Work or school", Recovery::Organization))
                            .child(link("More help", Recovery::Help)),
                    ),
            );
        column().flex_1().min_h(px(0.)).child(body).child(
            self.bottom()
                .child(self.text_button("Cancel", Some(Icon::Back), Action::Back, cx))
                .child(spacer())
                .child(self.primary(
                    "Unlock & compare",
                    Icon::Right,
                    ready.then_some(Action::SubmitUnlock),
                    cx,
                )),
        )
    }

    pub(super) fn submit_unlock(&mut self, cx: &mut Context<Self>) {
        if self
            .unlock
            .as_ref()
            .is_none_or(|form| form.input.field.len() == 0 || form.input.field.marked.is_some())
        {
            return;
        }
        let Some(form) = self.unlock.take() else { return };
        self.begin(Busy::Unlocking);
        let secret = form.input.field.into_secret();
        let load = cx.background_spawn(async move { form.challenge.unlock(secret) });
        self.finish_open(load, cx);
    }

    pub(super) fn toggle_unlock_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.unlock {
            form.input.field.verbatim = !form.input.field.verbatim;
            window.focus(&form.input.focus, cx);
        }
    }
}
