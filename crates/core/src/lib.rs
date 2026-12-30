//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod boost;
pub mod bubble;
pub mod calc;
pub mod chord;
pub mod codes;
pub mod config;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod habits;
pub mod headset;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod looks;
pub mod lyrics;
pub mod projects;
pub mod qr;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod send;
pub mod share;
pub mod song;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;

pub use smooth_shapes::{color, geom, rect, sketch, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth Desktop";
/// What it was called before.
pub const WAS: &str = "Smooth";
