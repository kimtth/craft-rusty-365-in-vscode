//! Shows one document and passes messages between it and the page.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use egui::Ui;
use serde_json::Value;

use crate::{Editor, open, theme};

pub enum Incoming {
    Open {
        name: String,
        bytes: Vec<u8>,
    },
    Save,
    /// A tool of the page's toolbar.
    Command {
        name: String,
        value: Value,
        bytes: Vec<u8>,
    },
}

pub enum Outgoing {
    Save {
        name: String,
        bytes: Vec<u8>,
    },
    Dirty(bool),
    Preview(Option<String>),
    /// What the page's tools show, as JSON.
    State(String),
    Failed(String),
}

pub type Inbox = Rc<RefCell<VecDeque<Incoming>>>;

/// Seconds without a change before the preview follows.
const PREVIEW_DELAY: f64 = 0.4;
/// A hidden page reports a tiny size; drawing at it would lose the zoom and the scroll position.
const MIN_WIDTH: f32 = 100.0;

pub struct App {
    inbox: Inbox,
    send: Box<dyn Fn(Outgoing)>,
    document: Option<(String, Box<dyn Editor>)>,
    dirty: bool,
    state: String,
    previewed: Option<String>,
    changed_at: f64,
}

impl App {
    pub fn new(ctx: &egui::Context, inbox: Inbox, send: Box<dyn Fn(Outgoing)>) -> Self {
        theme::apply(ctx);
        Self {
            inbox,
            send,
            document: None,
            dirty: false,
            state: String::new(),
            previewed: None,
            changed_at: 0.0,
        }
    }

    fn save(&mut self) {
        let Some((name, document)) = &mut self.document else {
            return;
        };
        match document.save() {
            Ok(bytes) => {
                (self.send)(Outgoing::Save {
                    name: name.clone(),
                    bytes,
                });
                document.mark_saved();
            }
            Err(error) => (self.send)(Outgoing::Failed(error)),
        }
    }

    fn receive(&mut self, ctx: &egui::Context, message: Incoming) {
        match message {
            Incoming::Open { name, bytes } => match open(&name, &bytes) {
                Ok(document) => {
                    self.document = Some((name, document));
                    self.dirty = false;
                    self.previewed = None;
                    self.state.clear();
                }
                Err(error) => (self.send)(Outgoing::Failed(error)),
            },
            Incoming::Save => self.save(),
            Incoming::Command { name, value, .. } if name == "theme" => {
                ctx.set_theme(if value == "dark" {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
            }
            Incoming::Command { name, value, bytes } => {
                if let Some((_, document)) = &mut self.document {
                    document.command(ctx, &name, &value, bytes);
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        loop {
            let Some(message) = self.inbox.borrow_mut().pop_front() else {
                break;
            };
            self.receive(&ctx, message);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save();
        }
        let Some((_, document)) = &mut self.document else {
            return;
        };
        if ui.available_width() >= MIN_WIDTH {
            document.show(ui);
        }
        if document.is_dirty() != self.dirty {
            self.dirty = document.is_dirty();
            (self.send)(Outgoing::Dirty(self.dirty));
        }
        let state = document.state().to_string();
        if state != self.state {
            (self.send)(Outgoing::State(state.clone()));
            self.state = state;
        }
        let now = ctx.input(|input| input.time);
        if document.preview() == self.previewed.as_deref() {
            self.changed_at = now;
        } else if self.previewed.is_none() || now - self.changed_at > PREVIEW_DELAY {
            self.previewed = document.preview().map(str::to_owned);
            (self.send)(Outgoing::Preview(self.previewed.clone()));
        } else {
            ctx.request_repaint_after_secs(0.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_opens_changes_and_saves_through_messages() {
        let ctx = egui::Context::default();
        let inbox = Inbox::default();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let log = heard.clone();
        let mut app = App::new(
            &ctx,
            inbox.clone(),
            Box::new(move |message| log.borrow_mut().push(message)),
        );
        let mut turn = |message| {
            inbox.borrow_mut().push_back(message);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| app.show(ui),
            );
            output.textures_delta.clear();
            std::mem::take(&mut *heard.borrow_mut())
        };
        turn(Incoming::Open {
            name: "a.md".into(),
            bytes: b"text".to_vec(),
        });
        let changed = turn(Incoming::Command {
            name: "heading".into(),
            value: 1.into(),
            bytes: Vec::new(),
        });
        assert!(
            changed
                .iter()
                .any(|message| matches!(message, Outgoing::Dirty(true)))
        );
        assert!(changed.iter().any(
            |message| matches!(message, Outgoing::State(state) if state.contains(r#""heading":1"#))
        ));
        let saved = turn(Incoming::Save);
        assert!(
            saved.iter().any(
                |message| matches!(message, Outgoing::Save { bytes, .. } if bytes == b"# text")
            )
        );
        assert!(
            saved
                .iter()
                .any(|message| matches!(message, Outgoing::Dirty(false)))
        );
    }
}
