//! Markdown and HTML source. A file keeps its encoding, its byte order mark and its line ends.

use std::ops::Range;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::text_edit::TextEditState;
use egui::{Color32, Context, FontId, Id, Margin, Rect, Sense, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::theme::{accent, desk};
use crate::{Editor, markdown, say};

const PAPER_WIDTH: f32 = 760.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Markdown,
    Html,
}

/// Positions in the text, counted in characters.
type Span = Range<usize>;

pub struct TextDocument {
    kind: Kind,
    original: Option<Vec<u8>>,
    text: String,
    saved: String,
    korean: bool,
    marked: bool,
    windows: bool,
    selection: Span,
    /// The selection to set, and the cursor to bring into view, in the next frame.
    next: Option<Span>,
    /// Where the selection is on screen, for the page's floating tools.
    anchor: Option<Rect>,
    preview: String,
    zoom: f32,
}

fn field() -> Id {
    Id::unique("document")
}

fn byte_at(text: &str, position: usize) -> usize {
    text.char_indices()
        .nth(position)
        .map_or(text.len(), |(at, _)| at)
}

fn bytes_of(text: &str, span: &Span) -> Range<usize> {
    byte_at(text, span.start)..byte_at(text, span.end)
}

impl TextDocument {
    pub fn open(bytes: &[u8], kind: Kind) -> Result<Self, String> {
        let marked = bytes.starts_with(b"\xef\xbb\xbf");
        let body = if marked { &bytes[3..] } else { bytes };
        let (text, korean) = match std::str::from_utf8(body) {
            Ok(text) => (text.to_owned(), false),
            Err(_) => {
                let (text, _, broken) = encoding_rs::EUC_KR.decode(body);
                if broken {
                    return Err(say(
                        "이 파일의 글자 형식을 알 수 없습니다",
                        "The text encoding of this file is unknown",
                        "このファイルの文字コードが分かりません",
                    )
                    .into());
                }
                (text.into_owned(), true)
            }
        };
        let windows = text.contains("\r\n");
        let text = text.replace("\r\n", "\n");
        let mut document = Self {
            kind,
            original: (!bytes.is_empty()).then(|| bytes.to_vec()),
            saved: text.clone(),
            text,
            korean,
            marked,
            windows,
            selection: 0..0,
            next: Some(0..0),
            anchor: None,
            preview: String::new(),
            zoom: 1.0,
        };
        document.refresh();
        Ok(document)
    }

    fn refresh(&mut self) {
        self.preview = match self.kind {
            Kind::Markdown => markdown::page(&self.text),
            Kind::Html => self.text.clone(),
        };
    }

    fn selected(&self) -> &str {
        &self.text[bytes_of(&self.text, &self.selection)]
    }

    /// Replaces a part of the text and selects `select`, as one undo step.
    fn replace(&mut self, ctx: &Context, span: &Span, with: &str, select: Span) {
        let mut state = TextEditState::load(ctx, field()).unwrap_or_default();
        let cursor = CCursorRange::two(
            CCursor::new(self.selection.start),
            CCursor::new(self.selection.end),
        );
        let mut undoer = state.undoer();
        undoer.add_undo(&(cursor, self.text.clone()));
        state.set_undoer(undoer);
        state.store(ctx, field());
        self.text.replace_range(bytes_of(&self.text, span), with);
        self.selection = select.clone();
        self.next = Some(select);
        self.refresh();
    }

    fn undo(&mut self, ctx: &Context, back: bool) {
        let Some(mut state) = TextEditState::load(ctx, field()) else {
            return;
        };
        let cursor = CCursorRange::two(
            CCursor::new(self.selection.start),
            CCursor::new(self.selection.end),
        );
        let now = (cursor, self.text.clone());
        let mut undoer = state.undoer();
        let then = if back {
            undoer.undo(&now)
        } else {
            undoer.redo(&now)
        }
        .cloned();
        state.set_undoer(undoer);
        state.store(ctx, field());
        if let Some((cursor, text)) = then {
            let [start, end] = cursor.sorted_cursors();
            self.text = text;
            self.next = Some(start.index.0..end.index.0);
            self.refresh();
        }
    }

    /// Puts signs around the selection, or takes them away when they are there.
    fn wrap(&mut self, ctx: &Context, open: &str, close: &str) {
        let (before, after) = (open.chars().count(), close.chars().count());
        let Span { start, end } = self.selection.clone();
        let picked = self.selected().to_owned();
        let count = self.text.chars().count();
        let around = start.saturating_sub(before)..(end + after).min(count);
        let outside = &self.text[bytes_of(&self.text, &around)];
        // Two stars are bold, not italic twice; one or three stars hold an italic one.
        let stars = |text: &str| text.chars().take_while(|letter| *letter == '*').count();
        let head: String = self.text[..byte_at(&self.text, start)]
            .chars()
            .rev()
            .collect();
        let fits = |count: usize| open != "*" || count % 2 == 1;
        if start >= before && outside == format!("{open}{picked}{close}") && fits(stars(&head)) {
            self.replace(ctx, &around, &picked, start - before..end - before);
        } else if picked.len() >= open.len() + close.len()
            && picked.starts_with(open)
            && picked.ends_with(close)
            && fits(stars(&picked))
        {
            let inner = picked[open.len()..picked.len() - close.len()].to_owned();
            self.replace(ctx, &(start..end), &inner, start..end - before - after);
        } else {
            self.replace(
                ctx,
                &(start..end),
                &format!("{open}{picked}{close}"),
                start + before..end + before,
            );
        }
    }

    /// The whole lines that the selection touches.
    fn lines(&self) -> Span {
        let letters: Vec<char> = self.text.chars().collect();
        let start = letters[..self.selection.start]
            .iter()
            .rposition(|letter| *letter == '\n')
            .map_or(0, |at| at + 1);
        let end = letters[self.selection.end..]
            .iter()
            .position(|letter| *letter == '\n')
            .map_or(letters.len(), |at| self.selection.end + at);
        start..end
    }

    /// Makes the lines a heading, a list or a quote, or plain text when they already are.
    fn prefix(&mut self, ctx: &Context, sign: &str) {
        let span = self.lines();
        let block = self.text[bytes_of(&self.text, &span)].to_owned();
        let same = !sign.is_empty()
            && block
                .split('\n')
                .enumerate()
                .all(|(index, line)| line_sign(line) == numbered(sign, index));
        let lines: Vec<String> = block
            .split('\n')
            .enumerate()
            .map(|(index, line)| {
                let rest = &line[line_sign(line).len()..];
                if same {
                    rest.to_owned()
                } else {
                    format!("{}{rest}", numbered(sign, index))
                }
            })
            .collect();
        let with = lines.join("\n");
        let end = span.start + with.chars().count();
        let select = if self.selection.is_empty() {
            end..end
        } else {
            span.start..end
        };
        self.replace(ctx, &span, &with, select);
    }

    /// Puts a block on lines of its own and selects `inner` characters from `at` in it.
    fn block(&mut self, ctx: &Context, block: &str, at: usize, inner: usize) {
        let start = self.selection.start;
        let before = &self.text[..byte_at(&self.text, start)];
        let lead = if before.is_empty() || before.ends_with("\n\n") {
            ""
        } else if before.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let from = start + lead.chars().count() + at;
        self.replace(
            ctx,
            &self.selection.clone(),
            &format!("{lead}{block}\n"),
            from..from + inner,
        );
    }

    fn matches(&self, query: &str) -> Vec<Span> {
        let lower = |text: &str| {
            text.chars()
                .map(|letter| letter.to_lowercase().next().unwrap_or(letter))
                .collect::<Vec<_>>()
        };
        let (text, query) = (lower(&self.text), lower(query));
        let mut found = Vec::new();
        let mut at = 0;
        while !query.is_empty() && at + query.len() <= text.len() {
            if text[at..].starts_with(&query) {
                found.push(at..at + query.len());
                at += query.len();
            } else {
                at += 1;
            }
        }
        found
    }

    fn find(&mut self, query: &str, back: bool) {
        let found = self.matches(query);
        let hit = if back {
            found
                .iter()
                .rev()
                .find(|span| span.end <= self.selection.start)
                .or(found.last())
        } else {
            found
                .iter()
                .find(|span| span.start >= self.selection.end)
                .or(found.first())
        };
        if let Some(hit) = hit {
            self.selection = hit.clone();
            self.next = Some(hit.clone());
        }
    }

    fn replace_all(&mut self, ctx: &Context, query: &str, with: &str) {
        let mut text = String::new();
        let mut from = 0;
        let found = self.matches(query);
        if found.is_empty() {
            return;
        }
        for span in found {
            text += &self.text[bytes_of(&self.text, &(from..span.start))];
            text += with;
            from = span.end;
        }
        let count = self.text.chars().count();
        text += &self.text[bytes_of(&self.text, &(from..count))];
        self.replace(ctx, &(0..count), &text, 0..0);
    }

    fn heading_of_line(&self) -> usize {
        let line = &self.text[bytes_of(&self.text, &self.lines())];
        let signs = line.chars().take_while(|letter| *letter == '#').count();
        if line[signs..].starts_with(' ') {
            signs.min(3)
        } else {
            0
        }
    }
}

fn numbered(sign: &str, index: usize) -> String {
    if sign == "1. " {
        format!("{}. ", index + 1)
    } else {
        sign.to_owned()
    }
}

/// The heading, list or quote sign at the start of a line.
fn line_sign(line: &str) -> &str {
    let heading = line.chars().take_while(|letter| *letter == '#').count();
    let number = line.chars().take_while(char::is_ascii_digit).count();
    let length = if line.starts_with("- [ ] ") || line.starts_with("- [x] ") {
        6
    } else if line.starts_with("- ")
        || line.starts_with("* ")
        || line.starts_with("+ ")
        || line.starts_with("> ")
    {
        2
    } else if (1..=6).contains(&heading) && line[heading..].starts_with(' ') {
        heading + 1
    } else if number > 0 && line[number..].starts_with(". ") {
        number + 2
    } else {
        0
    };
    &line[..length]
}

/// HTML source with coloured tags, values and comments.
fn html_layout(ui: &Ui, source: &str, width: f32, zoom: f32) -> LayoutJob {
    let font = FontId::monospace(13.5 * zoom);
    let dark = ui.visuals().dark_mode;
    let value = if dark {
        Color32::from_rgb(206, 145, 120)
    } else {
        Color32::from_rgb(163, 21, 21)
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut add = |text: &str, ink: Color32| {
        if !text.is_empty() {
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: ink,
                    line_height: Some(21.0 * zoom),
                    ..Default::default()
                },
            );
        }
    };
    let mut rest = source;
    while !rest.is_empty() {
        let open = rest.find('<').unwrap_or(rest.len());
        add(&rest[..open], ui.visuals().text_color());
        rest = &rest[open..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |at| at + 3);
            add(&rest[..end], ui.visuals().weak_text_color());
            rest = &rest[end..];
            continue;
        }
        let end = rest.find('>').map_or(rest.len(), |at| at + 1);
        for (index, part) in rest[..end].split_inclusive('"').enumerate() {
            add(part, if index % 2 == 0 { accent(ui) } else { value });
        }
        rest = &rest[end..];
    }
    job
}

impl Editor for TextDocument {
    fn show(&mut self, ui: &mut Ui) {
        let markdown = self.kind == Kind::Markdown;
        let area = ui.max_rect();
        let back = if markdown {
            desk(ui)
        } else {
            ui.visuals().panel_fill
        };
        ui.painter().rect_filled(area, 0.0, back);
        self.anchor = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let width = if markdown {
                    (PAPER_WIDTH * self.zoom).min(area.width() - 32.0)
                } else {
                    area.width()
                };
                let side = ((area.width() - width) / 2.0).max(0.0);
                let margin = if markdown {
                    (width * 0.08).min(64.0)
                } else {
                    20.0
                };
                let above = if markdown { 20.0 } else { 0.0 };
                let zoom = self.zoom;
                let active = bytes_of(&self.text, &self.lines());
                let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
                    let job = if markdown {
                        markdown::layout(ui, text.as_str(), &active, width, zoom)
                    } else {
                        html_layout(ui, text.as_str(), width, zoom)
                    };
                    ui.fonts_mut(|fonts| fonts.layout_job(job))
                };
                let paper = ui.painter().add(egui::Shape::Noop);
                ui.add_space(above);
                let output = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(side);
                        TextEdit::multiline(&mut self.text)
                            .id(field())
                            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(
                                margin as i8,
                                if markdown { 40 } else { 14 },
                            )))
                            .desired_width(width)
                            .min_size(vec2(0.0, area.height() - above * 2.0))
                            .lock_focus(true)
                            .hint_text(say(
                                "내용을 입력하세요",
                                "Start writing",
                                "ここに入力してください",
                            ))
                            .layouter(&mut layouter)
                            .show(ui)
                    })
                    .inner;
                ui.add_space(above);
                let rect = output.response.rect;
                if markdown {
                    ui.painter().set(
                        paper,
                        egui::Shape::rect_filled(rect, 4.0, ui.visuals().panel_fill),
                    );
                }
                if output.response.changed() {
                    self.refresh();
                }
                if let Some(range) = output.cursor_range {
                    let [start, end] = range.sorted_cursors();
                    self.selection = start.index.0..end.index.0;
                }
                if let Some(span) = self.next.take() {
                    let mut state = output.state;
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(span.start),
                        CCursor::new(span.end),
                    )));
                    state.store(ui.ctx(), field());
                    output.response.request_focus();
                    self.selection = span.clone();
                    let place = output
                        .galley
                        .pos_from_cursor(CCursor::new(span.end))
                        .translate(output.galley_pos.to_vec2());
                    ui.scroll_to_rect(place.expand(60.0), None);
                    ui.ctx().request_repaint();
                }
                if !self.selected().trim().is_empty()
                    && !ui.input(|input| input.pointer.primary_down())
                {
                    let from = output
                        .galley
                        .pos_from_cursor(CCursor::new(self.selection.start));
                    let to = output
                        .galley
                        .pos_from_cursor(CCursor::new(self.selection.end));
                    let whole = if from.min.y == to.min.y {
                        from.union(to)
                    } else {
                        Rect::from_min_max(from.min, to.max)
                    };
                    self.anchor = Some(whole.translate(output.galley_pos.to_vec2()))
                        .filter(|rect| area.intersects(*rect));
                }
                // Below a short text there is still paper to click on.
                if ui
                    .interact(rect, field().with("paper"), Sense::hover())
                    .hovered()
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
            });
    }

    fn save(&mut self) -> Result<Vec<u8>, String> {
        if let (Some(original), false) = (&self.original, self.is_dirty()) {
            return Ok(original.clone());
        }
        let text = if self.windows {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        let mut bytes = if self.marked {
            b"\xef\xbb\xbf".to_vec()
        } else {
            Vec::new()
        };
        if self.korean {
            let (encoded, _, lossy) = encoding_rs::EUC_KR.encode(&text);
            if lossy {
                return Err(say(
                    "이 파일의 글자 형식(EUC-KR)에 없는 글자가 있어 저장할 수 없습니다",
                    "The text has letters that this file's encoding (EUC-KR) cannot store",
                    "このファイルの文字コード (EUC-KR) にない文字があるため保存できません",
                )
                .into());
            }
            bytes.extend_from_slice(&encoded);
        } else {
            bytes.extend_from_slice(text.as_bytes());
        }
        self.original = Some(bytes.clone());
        self.saved = self.text.clone();
        Ok(bytes)
    }

    fn mark_saved(&mut self) {
        self.saved = self.text.clone();
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    fn preview(&self) -> Option<&str> {
        Some(&self.preview)
    }

    fn command(&mut self, ctx: &Context, name: &str, value: &Value, _: Vec<u8>) {
        let text = value.as_str().unwrap_or_default();
        let markdown = self.kind == Kind::Markdown;
        match name {
            "undo" => self.undo(ctx, true),
            "redo" => self.undo(ctx, false),
            "bold" if markdown => self.wrap(ctx, "**", "**"),
            "italic" if markdown => self.wrap(ctx, "*", "*"),
            "strike" if markdown => self.wrap(ctx, "~~", "~~"),
            "code" if markdown => self.wrap(ctx, "`", "`"),
            "bold" => self.wrap(ctx, "<strong>", "</strong>"),
            "italic" => self.wrap(ctx, "<em>", "</em>"),
            "code" => self.wrap(ctx, "<code>", "</code>"),
            "heading" => {
                let level = value.as_u64().unwrap_or(0) as usize;
                self.prefix(
                    ctx,
                    &if level == 0 {
                        String::new()
                    } else {
                        format!("{} ", "#".repeat(level))
                    },
                );
            }
            "list" => self.prefix(ctx, "- "),
            "ordered" => self.prefix(ctx, "1. "),
            "task" => self.prefix(ctx, "- [ ] "),
            "quote" => self.prefix(ctx, "> "),
            "codeblock" => {
                let code = self.selected().to_owned();
                self.block(ctx, &format!("```\n{code}\n```"), 4, code.chars().count());
            }
            "table" => {
                let title = say("제목", "Title", "見出し");
                self.block(
                    ctx,
                    &format!("| {title} | {title} |\n| --- | --- |\n|  |  |"),
                    2,
                    title.chars().count(),
                );
            }
            "link" | "image" => {
                let picked = self.selected().to_owned();
                let label = if picked.is_empty() {
                    text.to_owned()
                } else {
                    picked
                };
                let (sign, tag) = if name == "image" {
                    ("!", format!("<img src=\"{text}\" alt=\"{label}\">"))
                } else {
                    ("", format!("<a href=\"{text}\">{label}</a>"))
                };
                let with = if markdown {
                    format!("{sign}[{label}]({text})")
                } else {
                    tag
                };
                let end = self.selection.start + with.chars().count();
                self.replace(ctx, &self.selection.clone(), &with, end..end);
            }
            "find" => self.find(text, false),
            "find-back" => self.find(text, true),
            "replace" => {
                let (query, with) = (
                    value["find"].as_str().unwrap_or_default(),
                    value["with"].as_str().unwrap_or_default(),
                );
                if self.matches(query).contains(&self.selection) {
                    let end = self.selection.start + with.chars().count();
                    self.replace(ctx, &self.selection.clone(), with, end..end);
                }
                self.find(query, false);
            }
            "replace-all" => self.replace_all(
                ctx,
                value["find"].as_str().unwrap_or_default(),
                value["with"].as_str().unwrap_or_default(),
            ),
            "zoom" => {
                self.zoom = (self.zoom * value.as_f64().unwrap_or(1.0) as f32).clamp(0.5, 3.0)
            }
            "fit" => self.zoom = 1.0,
            _ => {}
        }
    }

    fn state(&self) -> Value {
        let picked = self.selected();
        json!({
            "heading": self.heading_of_line(),
            "letters": self.text.chars().filter(|letter| !letter.is_whitespace()).count(),
            "lines": self.text.lines().count(),
            "picked": picked.chars().count(),
            "text": if picked.len() < 200 { picked } else { "" },
            "zoom": self.zoom,
            "anchor": self.anchor.map(crate::rect_json),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markdown(text: &str) -> TextDocument {
        TextDocument::open(text.as_bytes(), Kind::Markdown).unwrap()
    }

    #[test]
    fn a_file_keeps_its_encoding_mark_and_line_ends() {
        let korean = encoding_rs::EUC_KR.encode("가나\r\n다").0.into_owned();
        let ctx = Context::default();
        for bytes in [
            b"\xef\xbb\xbfa\r\nb".to_vec(),
            korean,
            "mixed\r\nends\n".into(),
        ] {
            let mut document = TextDocument::open(&bytes, Kind::Html).unwrap();
            assert_eq!(
                document.save().unwrap(),
                bytes,
                "an unchanged file stays as it was"
            );
            document.replace(&ctx, &(0..0), "x", 1..1);
            let saved = document.save().unwrap();
            let again = TextDocument::open(&saved, Kind::Html).unwrap();
            assert_eq!(
                (again.text, again.korean, again.marked, again.windows),
                (
                    document.text,
                    document.korean,
                    document.marked,
                    document.windows
                )
            );
        }
    }

    #[test]
    fn letters_outside_the_encoding_are_not_lost() {
        let bytes = encoding_rs::EUC_KR.encode("가").0.into_owned();
        let mut document = TextDocument::open(&bytes, Kind::Html).unwrap();
        document.replace(&Context::default(), &(0..0), "😀", 0..0);
        assert!(document.save().is_err());
        assert!(document.is_dirty());
    }

    #[test]
    fn signs_go_on_and_off() {
        let ctx = Context::default();
        let mut document = markdown("한 글 끝");
        document.selection = 2..3;
        document.wrap(&ctx, "**", "**");
        assert_eq!(
            (document.text.as_str(), document.selected()),
            ("한 **글** 끝", "글")
        );
        document.wrap(&ctx, "*", "*");
        assert_eq!(document.text, "한 ***글*** 끝");
        document.wrap(&ctx, "*", "*");
        document.wrap(&ctx, "**", "**");
        assert_eq!(document.text, "한 글 끝");
    }

    #[test]
    fn line_signs_replace_each_other() {
        let ctx = Context::default();
        let mut document = markdown("가\n- 나\n# 다");
        document.selection = 0..document.text.chars().count();
        document.prefix(&ctx, "1. ");
        assert_eq!(document.text, "1. 가\n2. 나\n3. 다");
        document.prefix(&ctx, "1. ");
        assert_eq!(document.text, "가\n나\n다");
        document.prefix(&ctx, "## ");
        assert_eq!(
            (document.text.as_str(), document.heading_of_line()),
            ("## 가\n## 나\n## 다", 2)
        );
    }

    #[test]
    fn find_goes_around_and_replace_all_is_one_step() {
        let ctx = Context::default();
        let mut document = markdown("Ab ab 가ab");
        document.find("AB", false);
        document.find("AB", false);
        assert_eq!(document.selection, 3..5);
        document.find("AB", false);
        document.find("AB", false);
        assert_eq!(document.selection, 0..2);
        document.replace_all(&ctx, "ab", "다라마");
        assert_eq!(document.text, "다라마 다라마 가다라마");
        document.undo(&ctx, true);
        assert_eq!(document.text, "Ab ab 가ab");
    }
}
