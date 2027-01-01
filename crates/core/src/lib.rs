//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod banners;
pub mod bubble;
pub mod calc;
pub mod calls;
pub mod codes;
pub mod commands;
pub mod config;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod i18n;
pub mod ics;
pub mod kept;
pub mod layout;
pub mod looks;
pub mod plop;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use liquidows_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Liquidows";
