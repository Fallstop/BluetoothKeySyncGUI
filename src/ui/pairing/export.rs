use super::Dashboard;
use crate::companion::FILE;
pub(super) use crate::companion::bundled;
use gpui::{AppContext, Context};

impl Dashboard {
    pub(in crate::ui) fn export_app(&mut self, cx: &mut Context<Self>) {
        if !bundled() {
            cx.open_url("https://github.com/Fallstop/BluetoothKeySyncGUI/releases");
            return;
        }
        let home = std::env::home_dir().unwrap_or_default();
        let dialog = cx.prompt_for_new_path(&home, Some(FILE));
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        crate::companion::check_destination(&path).map(|_| path)
                    })
                    .await
                }
                Ok(Ok(None)) => return,
                _ => Err(anyhow::anyhow!(
                    "Open a file chooser portal or get the companion from Releases."
                )),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(path) => {
                        this.extras.export = Some(path);
                        this.navigate(crate::ui::Page::Devices);
                    }
                    Err(error) => this.notice(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
