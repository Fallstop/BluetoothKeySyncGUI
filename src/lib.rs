#![forbid(unsafe_code)]

pub mod cli;
mod companion;
mod configuration;
mod creation;
pub mod discovery;
mod engine;
mod model;
mod queue;
mod radio;
mod session;
mod settings;
mod tasks;
pub use creation::Creation;
pub use settings::*;

#[cfg(feature = "desktop")]
mod ui;
#[cfg(feature = "desktop")]
pub use ui::run as run_desktop;

pub use model::*;
pub use session::{MAX_UNLOCK_BYTES, Opening, PendingUnlock, Session, run_worker};
