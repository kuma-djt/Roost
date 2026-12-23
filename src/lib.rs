//! Roost: a display-only viewer that sits beside Pidgin.
//!
//! [`read`] turns recorded `pidgin-adapt` lines into events, [`tracks`] keeps the latest of each
//! track and works out what one [`settings`] file shows of it, [`maps`] finds the street maps on this
//! node, and [`serve`] puts it all on a page this machine alone can open.

pub mod maps;
pub mod read;
pub mod serve;
pub mod settings;
pub mod tracks;
