use super::{
    Action, Dashboard, Icon,
    config::FileAction,
    controls::{column, heading, row, strong},
    theme::BLUE,
};
use crate::discovery::Source;
use gpui::{BoxShadow, Context, Div, ExternalPaths, Role, Toggled, div, prelude::*, px, rgb};

impl Dashboard {
    fn source(&self, index: usize, drive: &Source, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let picked = self.chosen == Some(index);
        let kind = match drive {
            Source::Volume { encrypted: true, .. } => "Locked",
            _ if !drive.supports_updates() || !self.allow_writes => "Read-only",
            Source::Hive(_) => "Windows",
            Source::Volume { .. } => "NTFS",
        };
        let tile = self
            .button(
                ("drive", index),
                format!("{} · {} · {kind}", drive.title(), drive.location()),
                Action::Choose(index),
                cx,
            )
            .role(Role::RadioButton)
            .aria_toggled(if picked { Toggled::True } else { Toggled::False })
            .w_full()
            .h_full()
            .flex_none()
            .px(px(if self.compact { 13. } else { 19. }))
            .gap(px(15.))
            .rounded(px(15.))
            .bg(if picked { p.tint } else { p.tile })
            .border_color(if picked { p.accent } else { p.line })
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), p.line.opacity(0.68)),
                BoxShadow::new(
                    px(0.),
                    px(0.),
                    if picked { p.accent } else { gpui::transparent_black() },
                )
                .spread_radius(px(1.))
                .inset(),
            ])
            .hover(move |el| el.border_color(p.accent).bg(if picked { p.tint } else { p.hover }))
            .focus_visible(move |el| el.border_color(p.ink))
            .child(self.art.hardware(
                if drive.locked() { Icon::Lock } else { Icon::Drive },
                if self.compact { 42. } else { 52. },
                p.accent,
            ))
            .child(
                column()
                    .min_w(px(0.))
                    .flex_1()
                    .gap(px(3.))
                    .child(strong(drive.title()).text_size(px(16.)).truncate())
                    .child(self.data(drive.location())),
            )
            .child(
                row()
                    .gap(px(5.))
                    .flex_none()
                    .when(drive.locked(), |el| el.child(Icon::Lock.draw(14., p.warn)))
                    .child(strong(kind).text_size(px(13.)).text_color(if drive.locked() {
                        p.warn
                    } else {
                        p.muted
                    })),
            )
            .child(
                row()
                    .justify_center()
                    .size(px(22.))
                    .rounded_full()
                    .border_1()
                    .flex_none()
                    .border_color(if picked { rgb(BLUE).into() } else { p.line })
                    .bg(if picked { rgb(BLUE).into() } else { p.paper })
                    .when(picked, |el| el.child(Icon::Check.draw(15., gpui::white()))),
            );
        row().w_full().flex_none().h(px(if self.compact { 66. } else { 86. })).mb(px(11.)).child(tile)
    }

    fn open_paths(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let empty = self.drives.is_empty();
        let open = |folder| {
            let (text, icon) =
                if folder { ("Choose folder", Icon::Folder) } else { ("Open SYSTEM", Icon::File) };
            self.text_button(text, Some(icon), Action::Browse(folder), cx)
        };
        let compact = self.compact && !empty;
        let mut area = column()
            .flex_none()
            .gap(px(7.))
            .items_center()
            .justify_center()
            .mt(px(if compact { 2. } else { 9. }))
            .mb(px(5.))
            .rounded(px(15.))
            .border_1()
            .border_dashed()
            .border_color(p.muted.opacity(0.52))
            .bg(p.hover.opacity(0.38))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(p.accent).bg(p.tint));
        if empty {
            area = area
                .child(self.art.hardware(Icon::Folder, if self.compact { 64. } else { 108. }, p.accent))
                .child(strong("Drop a Windows folder or SYSTEM file here").text_size(px(16.)))
                .child(open(false));
        } else {
            area = area
                .when(!compact, |el| {
                    el.child(strong("Drop a Windows folder or SYSTEM file").text_size(px(14.)))
                })
                .child(
                    row()
                        .gap(px(8.))
                        .child(open(true))
                        .child(div().h(px(15.)).w(px(1.)).bg(p.line))
                        .child(open(false)),
                );
        }
        area.h(px(match (empty, self.compact) {
            (true, false) => 288.,
            (true, true) => 189.,
            (false, true) => 45.,
            _ => 106.,
        }))
    }

    pub(super) fn drives(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let empty = self.drives.is_empty();
        let selected = self.chosen.and_then(|i| self.drives.get(i));
        let encrypted = selected.is_some_and(Source::locked);
        let writable = selected
            .map_or_else(|| self.drives.iter().any(Source::supports_updates), Source::supports_updates);
        let header = column()
            .flex_none()
            .pt(px(if self.compact { 2. } else { 16. }))
            .pb(px(if self.compact { 10. } else { 25. }))
            .gap(px(6.))
            .child(
                heading(if empty { "No Windows drive found" } else { "Choose Windows drive" })
                    .when(self.compact, |el| el.text_size(px(23.)).line_height(px(29.))),
            )
            .when_some(self.import_file.as_ref(), |header, file| {
                header.child(
                    row()
                        .h(px(38.))
                        .rounded(px(10.))
                        .pl(px(12.))
                        .pr(px(4.))
                        .gap(px(8.))
                        .bg(p.tint)
                        .child(Icon::Import.draw(17., p.accent))
                        .child(strong("Import").text_color(p.accent))
                        .child(self.subtle(file.name.clone()).flex_1().min_w(px(0.)).truncate())
                        .child(
                            self.hit(
                                "detach-file",
                                "Remove configuration",
                                Action::Config(FileAction::Detach),
                                cx,
                            )
                            .size(px(31.))
                            .justify_center()
                            .child(Icon::Close.draw(15., p.muted)),
                        ),
                )
            });
        let mut list = self.focus_list(self.list("source-list").pt(px(2.)), cx);
        for (i, drive) in self.drives.iter().enumerate() {
            list = list.child(self.present_row(self.source(i, drive, cx), i));
        }
        list = list.child(self.open_paths(cx));
        let write_switch = writable.then(|| {
            let enabled = self.allow_writes;
            let label = "Allow Windows changes";
            self.hit("allow-writes", label, Action::AllowWrites, cx)
                .role(Role::Switch)
                .aria_toggled(if enabled { Toggled::True } else { Toggled::False })
                .flex_none()
                .px(px(10.))
                .gap(px(13.))
                .h(px(if self.compact { 51. } else { 71. }))
                .mb(px(if self.compact { 4. } else { 12. }))
                .child(Icon::Shield.draw(23., p.accent))
                .child(
                    column()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(2.))
                        .child(strong(label).text_size(px(14.)))
                        .child(self.subtle(if enabled {
                            "Requires a full Windows shutdown."
                        } else {
                            "Only Linux can be updated."
                        })),
                )
                .child(self.toggle("write-switch", enabled))
        });
        let (action, icon) = if empty {
            ("Choose folder", Icon::Folder)
        } else if encrypted {
            ("Unlock & compare", Icon::Lock)
        } else {
            ("Compare devices", Icon::Right)
        };
        let ready = if encrypted {
            if self.compact {
                "Linux approval, then BitLocker"
            } else {
                "Linux approval and BitLocker key"
            }
        } else if selected.is_some_and(|d| !d.supports_updates()) {
            "Windows is read-only"
        } else {
            "Linux approval required"
        };
        column().flex_1().min_h(px(0.)).child(header).child(list).children(write_switch).child(
            self.bottom()
                .child(
                    row()
                        .gap(px(8.))
                        .flex_1()
                        .child(Icon::Lock.draw(16., p.muted))
                        .child(self.subtle(ready)),
                )
                .child(self.primary(
                    action,
                    icon,
                    (empty || selected.is_some()).then_some(Action::Compare),
                    cx,
                )),
        )
    }
}
