//! Markdown: styled source for the editor, and HTML for the preview.

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Stroke, Ui};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, html::push_html};

use crate::theme::accent;

const BOLD: u16 = 1;
const ITALIC: u16 = 1 << 1;
const STRIKE: u16 = 1 << 2;
const CODE: u16 = 1 << 3;
const LINK: u16 = 1 << 4;
/// A sign such as `**` that only shows on the line with the cursor.
const MARK: u16 = 1 << 5;
const QUOTE: u16 = 1 << 6;
const BULLET: u16 = 1 << 7;
const BLOCK: u16 = 1 << 8;
const HEADING: [u16; 3] = [1 << 9, 1 << 10, 1 << 11];

const SIZE: f32 = 15.0;

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
}

/// The bold face, when the page gave one.
pub fn bold(ui: &Ui) -> FontFamily {
    let family = FontFamily::Name("bold".into());
    if ui.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        family
    } else {
        FontFamily::Proportional
    }
}

/// What every byte of the source looks like.
fn looks(source: &str) -> Vec<u16> {
    let mut looks = vec![0u16; source.len()];
    let add = |looks: &mut [u16], range: Range<usize>, look: u16| {
        looks[range].iter_mut().for_each(|byte| *byte |= look)
    };
    let ends = |looks: &mut [u16], range: &Range<usize>, length: usize| {
        if range.len() >= length * 2 {
            add(looks, range.start..range.start + length, MARK);
            add(looks, range.end - length..range.end, MARK);
        }
    };
    let leading = |range: &Range<usize>, sign: char| {
        source[range.clone()]
            .chars()
            .take_while(|letter| *letter == sign)
            .count()
    };
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                add(
                    &mut looks,
                    range.clone(),
                    HEADING[(level as usize - 1).min(2)],
                );
                let signs = leading(&range, '#');
                if signs > 0 {
                    let end = (range.start + signs + 1).min(range.end);
                    add(&mut looks, range.start..end, MARK);
                }
            }
            Event::Start(Tag::Strong) => {
                add(&mut looks, range.clone(), BOLD);
                ends(&mut looks, &range, 2);
            }
            Event::Start(Tag::Emphasis) => {
                add(&mut looks, range.clone(), ITALIC);
                ends(&mut looks, &range, 1);
            }
            Event::Start(Tag::Strikethrough) => {
                add(&mut looks, range.clone(), STRIKE);
                ends(&mut looks, &range, leading(&range, '~'));
            }
            Event::Code(_) => {
                add(&mut looks, range.clone(), CODE);
                ends(&mut looks, &range, leading(&range, '`'));
            }
            Event::Start(Tag::Link { .. }) => add(&mut looks, range, LINK | MARK),
            Event::Text(_) => looks[range].iter_mut().for_each(|byte| *byte &= !MARK),
            Event::Start(Tag::Image { .. }) => add(&mut looks, range, LINK),
            Event::Start(Tag::BlockQuote(_))
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::Rule => add(&mut looks, range, QUOTE),
            Event::Start(
                Tag::CodeBlock(CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) | Tag::Table(_),
            ) => add(&mut looks, range, BLOCK),
            Event::Start(Tag::Item) => {
                let end = source[range.clone()]
                    .find(' ')
                    .map_or(range.end, |space| range.start + space);
                add(&mut looks, range.start..end, BULLET);
            }
            Event::TaskListMarker(_) => add(&mut looks, range, BULLET),
            _ => {}
        }
    }
    looks
}

fn format(ui: &Ui, look: u16, active: bool, zoom: f32) -> TextFormat {
    let has = |flag: u16| look & flag != 0;
    let visuals = ui.visuals();
    if has(MARK) && !active {
        // The text must stay as long as the source, so a hidden sign is only very small.
        return TextFormat {
            font_id: FontId::proportional(0.5),
            color: Color32::TRANSPARENT,
            ..Default::default()
        };
    }
    let heading = HEADING.iter().position(|flag| has(*flag));
    let size = heading.map_or(if has(CODE | BLOCK) { SIZE - 1.5 } else { SIZE }, |level| {
        [27.0, 20.0, 16.5][level]
    }) * zoom;
    let family = if has(CODE | BLOCK) {
        FontFamily::Monospace
    } else if has(BOLD) || heading.is_some() {
        bold(ui)
    } else {
        FontFamily::Proportional
    };
    let ink = if has(LINK | BULLET) {
        accent(ui)
    } else if has(QUOTE | MARK) {
        visuals.weak_text_color()
    } else {
        visuals.text_color()
    };
    TextFormat {
        font_id: FontId::new(size, family),
        color: ink,
        italics: has(ITALIC),
        strikethrough: if has(STRIKE) {
            Stroke::new(1.0, ink)
        } else {
            Stroke::NONE
        },
        background: if has(CODE | BLOCK) {
            visuals.code_bg_color
        } else {
            Color32::TRANSPARENT
        },
        valign: egui::Align::Center,
        line_height: Some(size * if heading.is_some() { 1.5 } else { 1.75 }),
        ..Default::default()
    }
}

/// The source with its styles. Signs show only between the bytes of `active`, the cursor's lines.
pub fn layout(ui: &Ui, source: &str, active: &Range<usize>, width: f32, zoom: f32) -> LayoutJob {
    let looks = looks(source);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let inside = |at: usize| active.contains(&at) || at == active.end;
    let mut start = 0;
    let mut letters = source.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let end = at + letter.len_utf8();
        let ends = letters
            .peek()
            .is_none_or(|(next, _)| looks[*next] != looks[at] || inside(*next) != inside(at));
        if ends {
            let part = &source[start..end];
            // One character for one, so the cursor stays where it should be.
            let bullet = looks[at] & BULLET != 0 && matches!(part, "-" | "*" | "+");
            job.append(
                if bullet { "•" } else { part },
                0.0,
                format(ui, looks[at], inside(at), zoom),
            );
            start = end;
        }
    }
    if source.is_empty() {
        job.append("", 0.0, format(ui, 0, true, zoom));
    }
    job
}

const PAGE: &str = r#"<!DOCTYPE html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: https:; style-src 'unsafe-inline'">
<style>
:root { color-scheme: light dark }
body { margin: 0 auto; max-width: 760px; padding: 40px 48px; box-sizing: border-box; background: light-dark(#fff, #1f1f1f); color: light-dark(#232425, #e6e6e6);
  font: 15px/1.75 'Segoe UI', 'Malgun Gothic', 'Yu Gothic UI', sans-serif; overflow-wrap: anywhere }
h1 { font-size: 27px } h2 { font-size: 20px } h3 { font-size: 16.5px } h1, h2, h3 { line-height: 1.4; margin: 1.2em 0 .4em } h1:first-child { margin-top: 0 }
a { color: light-dark(#4f52b2, #a5a8f5) } img { max-width: 100% } hr { border: 0; border-top: 1px solid light-dark(#d7dbe0, #555) }
code, pre { font-family: 'Cascadia Code', Consolas, 'Malgun Gothic', monospace; font-size: 13.5px; background: light-dark(#f6f7f9, #292929); border-radius: 6px }
code { padding: 2px 5px } pre { padding: 12px 16px; overflow: auto } pre code { padding: 0 }
table { border-collapse: collapse } th, td { border: 1px solid light-dark(#d7dbe0, #555); padding: 6px 12px; text-align: left } th { background: light-dark(#f6f7f9, #292929) }
blockquote { margin: 0; padding: 0 16px; border-left: 3px solid light-dark(#d7dbe0, #555); color: light-dark(#5c6066, #b8b8bc) }
</style>"#;

/// The document as a whole page, with nothing that can run or load from the network but pictures.
pub fn page(source: &str) -> String {
    let mut html = PAGE.to_owned();
    push_html(&mut html, Parser::new_ext(source, options()));
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(source: &str) -> String {
        looks(source)
            .iter()
            .zip(source.bytes())
            .map(|(look, byte)| if look & MARK != 0 { '_' } else { byte as char })
            .collect()
    }

    #[test]
    fn only_the_signs_are_hidden() {
        assert_eq!(marked("# Big **bold** `code`"), "__Big __bold__ _code_");
        assert_eq!(
            marked("see [the *site*](https://a.b) now"),
            "see _the _site_______________ now"
        );
        assert_eq!(marked("2 * 3 * 4"), "2 * 3 * 4");
    }

    #[test]
    fn styled_text_keeps_the_length_of_the_source() {
        let ctx = egui::Context::default();
        let source = "# 제목\n\n- 하나\n* 둘\n1. **셋**\n\n| 가 | 나 |\n|---|---|\n| 1 | 2 |\n";
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = layout(ui, source, &(0..0), 500.0, 1.0);
            assert_eq!(job.text.chars().count(), source.chars().count());
        });
        output.textures_delta.clear();
    }
}
