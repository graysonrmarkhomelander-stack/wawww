//! BioShock 2 Remastered x Faith: Mirror's Edge movement from `faith_move` as an `.asi` mod.
//!
//! Build the DLL on Windows (`cargo build --release -p bs2_faith`), rename it to
//! `bs2faith.asi`, put it next to `bs2faith.ini` in the game folder, and load it with an ASI
//! loader. See `GUIA.md`.

pub mod config;
pub mod input;
pub mod mem;
pub mod runner;
pub mod world;

#[cfg(windows)]
mod win;
