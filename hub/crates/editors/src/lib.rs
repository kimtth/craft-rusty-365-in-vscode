//! The Rusty Office editors for formats the Craft engines do not cover. They draw documents only: the
//! page around them has the tools, sends their commands and shows their state.

use std::cell::Cell;

pub mod app;
pub mod board;
mod canvas;
mod history;
pub mod markdown;
pub mod mindmap;
pub mod text;
mod theme;

/// One open document. The page that hosts the app loads and stores the bytes.
pub trait Editor {
    fn show(&mut self, ui: &mut egui::Ui);
    fn save(&mut self) -> Result<Vec<u8>, String>;
    fn mark_saved(&mut self);
    fn is_dirty(&self) -> bool;
    /// HTML for the page to show beside the editor, when the document has any.
    fn preview(&self) -> Option<&str> {
        None
    }
    /// Does what a tool of the page asks. `bytes` holds a file when the tool brings one.
    fn command(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        value: &serde_json::Value,
        bytes: Vec<u8>,
    );
    /// What the page's tools need to know.
    fn state(&self) -> serde_json::Value;
}

thread_local! {
    static LANGUAGE: Cell<usize> = const { Cell::new(0) };
}

/// The interface language: `ko`, `en` or `ja`.
pub fn set_language(code: &str) {
    LANGUAGE.set(match code {
        "en" => 1,
        "ja" => 2,
        _ => 0,
    });
}

/// The words for the interface language.
pub(crate) fn say(
    korean: &'static str,
    english: &'static str,
    japanese: &'static str,
) -> &'static str {
    [korean, english, japanese][LANGUAGE.get()]
}

pub(crate) fn rect_json(rect: egui::Rect) -> serde_json::Value {
    serde_json::json!([
        rect.min.x.round(),
        rect.min.y.round(),
        rect.width().round(),
        rect.height().round()
    ])
}

/// Opens a document by its file name. Empty bytes make a new document.
pub fn open(name: &str, bytes: &[u8]) -> Result<Box<dyn Editor>, String> {
    let extension = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    Ok(match extension.as_str() {
        "xmind" => Box::new(mindmap::MindMap::open(bytes)?),
        "whiteboard" => Box::new(board::Board::open(bytes)?),
        "html" | "htm" => Box::new(text::TextDocument::open(bytes, text::Kind::Html)?),
        "md" | "markdown" => Box::new(text::TextDocument::open(bytes, text::Kind::Markdown)?),
        _ => {
            return Err(format!(
                "{}: {name}",
                say(
                    "지원하지 않는 형식입니다",
                    "This format is not supported",
                    "対応していない形式です"
                )
            ));
        }
    })
}
