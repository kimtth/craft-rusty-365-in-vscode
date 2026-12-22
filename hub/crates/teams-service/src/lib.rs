//! Teams chats, channels, messages and calendar for CraftHub.
//!
//! Reads always come from the local store. Live mode fills the store from Teams through the
//! rusty-teams engine; demo mode fills it with sample data and writes to it directly.

mod demo;
mod live;
mod service;
mod view;

pub use service::{Outbox, Service};
