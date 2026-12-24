//! Teams chats, channels, messages and calendar for Rusty Office.
//!
//! Reads always come from the local store. Live mode fills the store from Teams through the
//! rusty-teams engine; demo mode fills it with sample data and writes to it directly.

mod demo;
mod live;
mod orgs;
mod service;
mod view;

pub use service::{Outbox, Service};
