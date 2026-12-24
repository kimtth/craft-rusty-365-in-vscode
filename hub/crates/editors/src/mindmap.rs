//! Mind maps in the XMind file format: a ZIP whose `content.json` holds the sheets.
//! Everything this editor does not show stays in the JSON tree and goes back into the file.

use std::io::{Cursor, Read as _, Write as _};

use egui::text::CCursorRange;
use egui::text_edit::TextEditState;
use egui::{
    Align2, Color32, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui,
    Vec2, pos2, vec2,
};
use serde_json::{Map, Value, json};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::canvas::{View, color, ink_on};
use crate::history::History;
use crate::markdown::bold;
use crate::theme::accent;
use crate::{Editor, say};

const CONTENT: &str = "content.json";
const MAX_CONTENT_BYTES: u64 = 64 << 20;
const LEVEL_GAP: f32 = 56.0;
const SIBLING_GAP: [f32; 3] = [0.0, 26.0, 6.0];
const BRANCHES: [Color32; 6] = [
    Color32::from_rgb(91, 127, 214),
    Color32::from_rgb(214, 138, 60),
    Color32::from_rgb(79, 157, 105),
    Color32::from_rgb(164, 95, 196),
    Color32::from_rgb(201, 86, 107),
    Color32::from_rgb(43, 146, 160),
];
/// XMind's names for branches on both sides, and on the right only.
const BOTH_SIDES: &str = "org.xmind.ui.map.unbalanced";
const RIGHT_SIDE: &str = "org.xmind.ui.logic.right";

/// The child positions that lead from the central topic to a topic.
type Path = Vec<usize>;

pub struct MindMap {
    original: Option<Vec<u8>>,
    sheets: History<Value>,
    sheet: usize,
    selected: Path,
    editing: Option<String>,
    dragging: Option<Path>,
    view: View,
    fitted: bool,
    /// Where the selected topic is on screen, for the page's floating tools.
    anchor: Option<Rect>,
}

struct Node {
    path: Path,
    rect: Rect,
    title: String,
    folded: bool,
    noted: bool,
    linked: bool,
    fill: Option<Color32>,
    /// Left of the central topic.
    left: bool,
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn new_topic(title: &str) -> Value {
    json!({ "id": new_id(), "class": "topic", "title": title })
}

fn new_sheet(title: &str) -> Value {
    let mut root = new_topic(say("중심 주제", "Central topic", "中心トピック"));
    root["structureClass"] = json!(BOTH_SIDES);
    json!({ "id": new_id(), "class": "sheet", "rootTopic": root, "title": title })
}

fn sheet_name(number: usize) -> String {
    format!("{} {number}", say("시트", "Sheet", "シート"))
}

fn new_title() -> &'static str {
    say("새 주제", "New topic", "新しいトピック")
}

/// How many main branches are on the right. The rest are on the left.
fn on_the_right(root: &Value) -> usize {
    let count = children(root).len();
    let right_only = root["structureClass"]
        .as_str()
        .is_some_and(|class| !class.contains(".map"));
    if right_only { count } else { count.div_ceil(2) }
}

fn children(topic: &Value) -> &[Value] {
    topic["children"]["attached"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

fn children_mut(topic: &mut Value) -> &mut Vec<Value> {
    if !topic["children"].is_object() {
        topic["children"] = json!({});
    }
    let list = &mut topic["children"]["attached"];
    if !list.is_array() {
        *list = json!([]);
    }
    list.as_array_mut().expect("an array was just stored")
}

fn topic<'a>(root: &'a Value, path: &[usize]) -> Option<&'a Value> {
    path.iter()
        .try_fold(root, |topic, index| children(topic).get(*index))
}

fn topic_mut<'a>(root: &'a mut Value, path: &[usize]) -> Option<&'a mut Value> {
    path.iter().try_fold(root, |topic, index| {
        topic
            .pointer_mut("/children/attached")?
            .as_array_mut()?
            .get_mut(*index)
    })
}

fn title(topic: &Value) -> String {
    topic["title"].as_str().unwrap_or_default().to_owned()
}

fn folded(topic: &Value) -> bool {
    topic["branch"] == "folded" && !children(topic).is_empty()
}

/// Summaries and boundaries name child positions as `(first,last)`. They follow their topics when
/// a child is added or removed, and go away with their last topic.
fn shift_ranges(parent: &mut Value, at: usize, added: bool) {
    let mut gone = Vec::new();
    for key in ["summaries", "boundaries"] {
        let Some(entries) = parent.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        entries.retain_mut(|entry| {
            let parsed = entry["range"].as_str().and_then(|range| {
                let (first, last) = range
                    .strip_prefix('(')?
                    .strip_suffix(')')?
                    .split_once(',')?;
                Some((
                    first.trim().parse::<usize>().ok()?,
                    last.trim().parse::<usize>().ok()?,
                ))
            });
            let Some((mut first, mut last)) = parsed else {
                return true;
            };
            if added {
                first += usize::from(first >= at);
                last += usize::from(last >= at);
            } else {
                if first == at && last == at {
                    gone.extend(entry["topicId"].as_str().map(str::to_owned));
                    return false;
                }
                first -= usize::from(first > at);
                last -= usize::from(last >= at);
            }
            entry["range"] = json!(format!("({first},{last})"));
            true
        });
    }
    if let Some(summaries) = parent
        .pointer_mut("/children/summary")
        .and_then(Value::as_array_mut)
    {
        summaries.retain(|topic| {
            !topic["id"]
                .as_str()
                .is_some_and(|id| gone.iter().any(|gone| gone == id))
        });
    }
}

fn insert(parent: &mut Value, at: usize, child: Value) {
    let list = children_mut(parent);
    let at = at.min(list.len());
    list.insert(at, child);
    shift_ranges(parent, at, true);
}

fn remove(parent: &mut Value, at: usize) -> Value {
    let child = children_mut(parent).remove(at);
    shift_ranges(parent, at, false);
    child
}

fn valid(sheets: &Value) -> bool {
    fn topic_ok(topic: &Value) -> bool {
        topic["id"].is_string() && children(topic).iter().all(topic_ok)
    }
    sheets.as_array().is_some_and(|sheets| {
        !sheets.is_empty() && sheets.iter().all(|sheet| topic_ok(&sheet["rootTopic"]))
    })
}

impl MindMap {
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let (original, sheets) = if bytes.is_empty() {
            (None, json!([new_sheet(&sheet_name(1))]))
        } else {
            let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| {
                say(
                    "XMind 파일이 아니거나 손상되었습니다",
                    "This is not an XMind file, or it is damaged",
                    "XMind ファイルではないか、壊れています",
                )
            })?;
            let content = archive.by_name(CONTENT).map_err(|_| {
                say(
                    "XMind 8 이전 형식은 지원하지 않습니다. XMind에서 새 형식으로 저장하세요",
                    "Files from XMind 8 and older are not supported. Save the file again in a newer XMind",
                    "XMind 8 以前の形式には対応していません。新しい XMind で保存し直してください",
                )
            })?;
            let mut text = String::new();
            content
                .take(MAX_CONTENT_BYTES)
                .read_to_string(&mut text)
                .map_err(|error| error.to_string())?;
            let sheets: Value =
                serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| {
                    say(
                        "content.json을 읽을 수 없습니다",
                        "content.json cannot be read",
                        "content.json を読めません",
                    )
                })?;
            (Some(bytes.to_vec()), sheets)
        };
        if !valid(&sheets) {
            return Err(say(
                "마인드맵 구조가 올바르지 않습니다",
                "The structure of this mind map is not valid",
                "マインドマップの構造が正しくありません",
            )
            .into());
        }
        Ok(Self {
            original,
            sheets: History::new(sheets),
            sheet: 0,
            selected: Vec::new(),
            editing: None,
            dragging: None,
            view: View::default(),
            fitted: false,
            anchor: None,
        })
    }

    fn root(&self) -> &Value {
        &self.sheets.get()[self.sheet]["rootTopic"]
    }

    fn edit(&mut self, change: impl FnOnce(&mut Value)) {
        let sheet = self.sheet;
        self.sheets
            .edit(|sheets| change(&mut sheets[sheet]["rootTopic"]));
    }

    fn add_child(&mut self) {
        let path = self.selected.clone();
        let at = topic(self.root(), &path).map_or(0, |topic| children(topic).len());
        self.edit(|root| {
            if let Some(parent) = topic_mut(root, &path) {
                insert(parent, at, new_topic(new_title()));
                if let Some(parent) = parent.as_object_mut() {
                    parent.remove("branch");
                }
            }
        });
        self.selected.push(at);
        self.editing = Some(new_title().into());
    }

    fn add_sibling(&mut self) {
        let Some((last, parent)) = self.selected.split_last() else {
            return self.add_child();
        };
        let (at, parent) = (last + 1, parent.to_vec());
        self.edit(|root| {
            if let Some(parent) = topic_mut(root, &parent) {
                insert(parent, at, new_topic(new_title()));
            }
        });
        self.selected = [parent, vec![at]].concat();
        self.editing = Some(new_title().into());
    }

    fn delete(&mut self) {
        let Some((last, parent)) = self.selected.split_last() else {
            return;
        };
        let (at, parent) = (*last, parent.to_vec());
        self.edit(|root| {
            if let Some(parent) = topic_mut(root, &parent) {
                remove(parent, at);
            }
        });
        self.selected = parent;
    }

    fn rename(&mut self, text: &str) {
        let path = self.selected.clone();
        if topic(self.root(), &path).is_none_or(|topic| title(topic) == text) {
            return;
        }
        self.edit(|root| {
            if let Some(topic) = topic_mut(root, &path).and_then(Value::as_object_mut) {
                topic.insert("title".into(), json!(text));
                // The old text with its letter formats would hide the new title in XMind.
                topic.remove("attributedTitle");
            }
        });
    }

    /// Stores a value in the selected topic, or takes the key away.
    fn set(&mut self, key: &str, value: Option<Value>) {
        let path = self.selected.clone();
        self.edit(|root| {
            if let Some(topic) = topic_mut(root, &path).and_then(Value::as_object_mut) {
                match value {
                    Some(value) => topic.insert(key.into(), value),
                    None => topic.remove(key),
                };
            }
        });
    }

    fn set_color(&mut self, chosen: &str) {
        let Some(topic) = topic(self.root(), &self.selected) else {
            return;
        };
        let mut style = if topic["style"].is_object() {
            topic["style"].clone()
        } else {
            json!({ "id": new_id(), "properties": {} })
        };
        if let Some(style) = style.as_object_mut() {
            let properties = style.entry("properties").or_insert_with(|| json!({}));
            if let Some(properties) = properties.as_object_mut() {
                if chosen.is_empty() {
                    properties.remove("svg:fill");
                } else {
                    properties.insert("svg:fill".into(), json!(chosen));
                }
            }
        }
        let empty = style["properties"].as_object().is_none_or(Map::is_empty);
        self.set("style", (!empty).then_some(style));
    }

    fn set_both_sides(&mut self, both: bool) {
        self.edit(|root| {
            root["structureClass"] = json!(if both { BOTH_SIDES } else { RIGHT_SIDE })
        });
        self.fitted = false;
    }

    fn toggle_fold(&mut self) {
        let path = self.selected.clone();
        self.edit(|root| {
            let Some(topic) = topic_mut(root, &path) else {
                return;
            };
            let fold = !folded(topic) && !children(topic).is_empty();
            if let Some(topic) = topic.as_object_mut() {
                if fold {
                    topic.insert("branch".into(), json!("folded"));
                } else {
                    topic.remove("branch");
                }
            }
        });
    }

    /// Moves a branch under another topic. A branch cannot go under itself.
    fn move_to(&mut self, from: &[usize], to: &[usize]) {
        let Some((at, parent)) = from.split_last() else {
            return;
        };
        if to.starts_with(from) || to == parent {
            return;
        }
        let mut target = to.to_vec();
        // Taking the branch out moves the later siblings up by one.
        if to.len() > parent.len() && to.starts_with(parent) && to[parent.len()] > *at {
            target[parent.len()] -= 1;
        }
        let end = topic(self.root(), to).map_or(0, |topic| children(topic).len());
        self.edit(|root| {
            let Some(branch) = topic_mut(root, parent).map(|parent| remove(parent, *at)) else {
                return;
            };
            if let Some(target) = topic_mut(root, &target) {
                insert(target, end, branch);
            }
        });
        target.push(end);
        self.selected = target;
    }

    fn navigate(&mut self, key: Key) {
        let siblings = |map: &Self| {
            let (_, parent) = map.selected.split_last()?;
            topic(map.root(), parent).map(|parent| children(parent).len())
        };
        // On the left of the map, left leads outwards.
        let left = self
            .selected
            .first()
            .is_some_and(|first| *first >= on_the_right(self.root()));
        let key = match key {
            Key::ArrowLeft if left => Key::ArrowRight,
            Key::ArrowRight if left => Key::ArrowLeft,
            Key::ArrowLeft if self.selected.is_empty() => {
                let first = on_the_right(self.root());
                if first < children(self.root()).len() {
                    self.selected.push(first);
                }
                return;
            }
            key => key,
        };
        match key {
            Key::ArrowLeft => {
                self.selected.pop();
            }
            Key::ArrowRight => {
                if topic(self.root(), &self.selected)
                    .is_some_and(|topic| !children(topic).is_empty() && !folded(topic))
                {
                    self.selected.push(0);
                }
            }
            Key::ArrowUp => {
                if let Some(last) = self.selected.last_mut() {
                    *last = last.saturating_sub(1);
                }
            }
            Key::ArrowDown => {
                if let (Some(count), Some(last)) = (siblings(self), self.selected.last_mut()) {
                    *last = (*last + 1).min(count.saturating_sub(1));
                }
            }
            _ => {}
        }
    }

    fn keys(&mut self, ui: &Ui) {
        if self.editing.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let press = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
        if press(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || press(Modifiers::COMMAND, Key::Y)
        {
            self.sheets.redo();
        } else if press(Modifiers::COMMAND, Key::Z) {
            self.sheets.undo();
        } else if press(Modifiers::NONE, Key::Tab) {
            self.add_child();
        } else if press(Modifiers::NONE, Key::Enter) {
            self.add_sibling();
        } else if press(Modifiers::NONE, Key::Delete) || press(Modifiers::NONE, Key::Backspace) {
            self.delete();
        } else if press(Modifiers::NONE, Key::F2) {
            self.editing = topic(self.root(), &self.selected).map(title);
        } else if press(Modifiers::NONE, Key::Space) {
            self.toggle_fold();
        }
        for key in [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ] {
            if press(Modifiers::NONE, key) {
                self.navigate(key);
            }
        }
    }

    fn layout(&self, ui: &Ui) -> Vec<Node> {
        let root = self.root();
        let mut nodes = vec![node(ui, root, &[], Pos2::ZERO)];
        if nodes[0].folded {
            return nodes;
        }
        let center = nodes[0].rect.center();
        let right = on_the_right(root);
        for (left, indexes) in [(false, 0..right), (true, right..children(root).len())] {
            let mut side = Vec::new();
            let mut below = 0.0;
            for index in indexes {
                let at = pos2(nodes[0].rect.right() + LEVEL_GAP, below);
                below += place(ui, &children(root)[index], &mut vec![index], at, &mut side)
                    + SIBLING_GAP[1];
            }
            let shift = center.y - (below - SIBLING_GAP[1]) / 2.0;
            for node in &mut side {
                node.rect = node.rect.translate(vec2(0.0, shift));
                if left {
                    node.left = true;
                    node.rect = Rect::from_min_size(
                        pos2(2.0 * center.x - node.rect.right(), node.rect.top()),
                        node.rect.size(),
                    );
                }
            }
            nodes.extend(side);
        }
        nodes
    }

    fn map(&mut self, ui: &mut Ui) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let area = response.rect;
        painter.rect_filled(area, 0.0, ui.visuals().faint_bg_color);
        self.anchor = None;
        let nodes = self.layout(ui);
        if !self.fitted || self.view.outgrown(area) {
            let all = nodes
                .iter()
                .fold(Rect::NOTHING, |all, node| all.union(node.rect));
            self.view.fit(area, all);
            self.fitted = true;
        }
        self.view.handle(ui, area, &response);
        let pointer = response
            .interact_pointer_pos()
            .or(response.hover_pos())
            .map(|point| self.view.to_world(area, point));
        let hit = pointer.and_then(|point| nodes.iter().find(|node| node.rect.contains(point)));

        if (response.clicked() || response.double_clicked() || response.drag_started())
            && self.editing.is_some()
        {
            let text = self.editing.take().unwrap_or_default();
            self.rename(&text);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.dragging = hit
                .filter(|node| !node.path.is_empty())
                .map(|node| node.path.clone());
        }
        if response.clicked()
            && let Some(node) = hit
        {
            self.selected = node.path.clone();
        }
        if response.double_clicked()
            && let Some(node) = hit
        {
            self.editing = Some(node.title.clone());
        }
        if response.dragged_by(egui::PointerButton::Primary) && self.dragging.is_none() {
            self.view.pan(response.drag_delta());
        }
        let target = hit.map(|node| node.path.clone());
        if response.drag_stopped()
            && let (Some(from), Some(to)) = (self.dragging.take(), &target)
        {
            self.move_to(&from, to);
        }

        let zoom = self.view.zoom;
        let color_of = |path: &[usize]| {
            path.first().map_or(Color32::from_gray(120), |first| {
                BRANCHES[first % BRANCHES.len()]
            })
        };
        for node in &nodes {
            let Some((_, parent)) = node.path.split_last() else {
                continue;
            };
            let Some(parent) = nodes.iter().find(|other| other.path == parent) else {
                continue;
            };
            let (from, to) = if node.left {
                (parent.rect.left_center(), node.rect.right_center())
            } else {
                (parent.rect.right_center(), node.rect.left_center())
            };
            let (from, to) = (
                self.view.to_screen(area, from),
                self.view.to_screen(area, to),
            );
            let bend = vec2((to.x - from.x) / 2.0, 0.0);
            let stroke = Stroke::new(2.0 * zoom.max(0.5), color_of(&node.path));
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [from, from + bend, to - bend, to],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        }
        let dark = ui.visuals().dark_mode;
        let mut editor = None;
        for node in &nodes {
            let rect = self.view.rect(area, node.rect);
            let branch = color_of(&node.path);
            let fill = node.fill.unwrap_or_else(|| match node.path.len() {
                0 if dark => Color32::from_rgb(218, 220, 245),
                0 => Color32::from_rgb(43, 45, 66),
                1 => ui
                    .visuals()
                    .panel_fill
                    .lerp_to_gamma(branch, if dark { 0.35 } else { 0.22 }),
                _ => Color32::TRANSPARENT,
            });
            let ink = if fill == Color32::TRANSPARENT {
                ui.visuals().text_color()
            } else {
                ink_on(fill)
            };
            painter.rect_filled(rect, rect.height() / 2.0, fill);
            let dropping = self.dragging.is_some() && target.as_deref() == Some(&node.path);
            let selected = node.path == self.selected;
            if selected || dropping {
                painter.rect_stroke(
                    rect.expand(3.0),
                    rect.height() / 2.0 + 3.0,
                    Stroke::new(2.0, accent(ui)),
                    StrokeKind::Outside,
                );
            }
            if selected && self.editing.is_some() {
                editor = Some(rect);
            } else {
                let galley = painter.layout(
                    node.title.clone(),
                    font(ui, node.path.len(), zoom),
                    ink,
                    TEXT_WIDTH * zoom,
                );
                painter.galley(rect.center() - galley.size() / 2.0, galley, ink);
            }
            if selected
                && self.editing.is_none()
                && self.dragging.is_none()
                && !response.dragged()
                && area.intersects(rect)
            {
                self.anchor = Some(rect);
            }
            for (shown, side) in [(node.noted, 6.0), (node.linked, 16.0)] {
                if shown {
                    painter.circle_filled(
                        rect.right_top() + vec2(-side * zoom, 3.0 * zoom),
                        3.0 * zoom,
                        if side < 10.0 {
                            Color32::from_rgb(214, 158, 46)
                        } else {
                            accent(ui)
                        },
                    );
                }
            }
            if node.folded {
                let at = if node.left {
                    rect.left_center() - vec2(12.0 * zoom, 0.0)
                } else {
                    rect.right_center() + vec2(12.0 * zoom, 0.0)
                };
                painter.circle(
                    at,
                    8.0 * zoom,
                    ui.visuals().panel_fill,
                    Stroke::new(1.5, branch),
                );
                painter.text(
                    at,
                    Align2::CENTER_CENTER,
                    "+",
                    FontId::proportional(13.0 * zoom),
                    branch,
                );
            }
        }
        if let (Some(rect), Some(text)) = (editor, &mut self.editing) {
            let edit = ui.put(
                rect.expand2(vec2(20.0, 2.0)),
                TextEdit::singleline(text).align(egui::Align2::CENTER_CENTER),
            );
            if !edit.has_focus() {
                // Typing replaces the old title.
                let mut state = TextEditState::load(ui.ctx(), edit.id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::select_all_str(text)));
                state.store(ui.ctx(), edit.id);
            }
            edit.request_focus();
            let (enter, escape) = ui.input(|input| {
                (
                    input.key_pressed(Key::Enter),
                    input.key_pressed(Key::Escape),
                )
            });
            if escape {
                self.editing = None;
            } else if enter {
                let text = self.editing.take().unwrap_or_default();
                self.rename(&text);
            }
        }
    }
}

const TEXT_WIDTH: f32 = 260.0;

fn font(ui: &Ui, level: usize, zoom: f32) -> FontId {
    let family = if level == 0 {
        bold(ui)
    } else {
        egui::FontFamily::Proportional
    };
    FontId::new([17.0, 15.0, 14.0][level.min(2)] * zoom, family)
}

fn node(ui: &Ui, topic: &Value, path: &[usize], at: Pos2) -> Node {
    let title = title(topic);
    let text = ui.painter().layout(
        title.clone(),
        font(ui, path.len(), 1.0),
        Color32::BLACK,
        TEXT_WIDTH,
    );
    let fill = topic["style"]["properties"]["svg:fill"]
        .as_str()
        .and_then(color);
    let room = match path.len() {
        0 => vec2(52.0, 26.0),
        1 => vec2(36.0, 15.0),
        _ if fill.is_some() => vec2(24.0, 8.0),
        _ => vec2(16.0, 8.0),
    };
    Node {
        path: path.to_vec(),
        rect: Rect::from_min_size(at, text.size().max(vec2(24.0, 16.0)) + room),
        title,
        folded: folded(topic),
        noted: topic["notes"].is_object(),
        linked: topic["href"].is_string(),
        fill,
        left: false,
    }
}

/// Places a branch with its top-left corner at `at` and returns its height.
fn place(ui: &Ui, topic: &Value, path: &mut Path, at: Pos2, nodes: &mut Vec<Node>) -> f32 {
    let position = nodes.len();
    nodes.push(node(ui, topic, path, at));
    let size = nodes[position].rect.size();
    let gap = SIBLING_GAP[(path.len() + 1).min(2)];
    let mut below = 0.0;
    if !nodes[position].folded {
        for (index, child) in children(topic).iter().enumerate() {
            path.push(index);
            below += place(ui, child, path, at + vec2(size.x + LEVEL_GAP, below), nodes) + gap;
            path.pop();
        }
    }
    let below = (below - gap).max(0.0);
    let height = below.max(size.y);
    let shift: Vec2 = vec2(0.0, (height - size.y) / 2.0);
    nodes[position].rect = nodes[position].rect.translate(shift);
    if below < size.y {
        let center = vec2(0.0, (size.y - below) / 2.0);
        nodes[position + 1..]
            .iter_mut()
            .for_each(|node| node.rect = node.rect.translate(center));
    }
    height
}

impl Editor for MindMap {
    fn show(&mut self, ui: &mut Ui) {
        self.keys(ui);
        // Undo can take the open sheet away.
        self.sheet = self.sheet.min(
            self.sheets
                .get()
                .as_array()
                .map_or(0, |sheets| sheets.len() - 1),
        );
        if topic(self.root(), &self.selected).is_none() {
            self.selected.clear();
        }
        self.map(ui);
    }

    fn save(&mut self) -> Result<Vec<u8>, String> {
        if let (Some(original), false) = (&self.original, self.is_dirty()) {
            return Ok(original.clone());
        }
        let content = serde_json::to_vec(self.sheets.get()).map_err(|error| error.to_string())?;
        let bytes = write(self.original.as_deref(), &content).map_err(|error| error.to_string())?;
        self.original = Some(bytes.clone());
        Ok(bytes)
    }

    fn mark_saved(&mut self) {
        self.sheets.mark_saved();
    }

    fn command(&mut self, _: &egui::Context, name: &str, value: &Value, _: Vec<u8>) {
        let text = value.as_str().unwrap_or_default();
        let filled = (!text.is_empty()).then_some(text);
        match name {
            "undo" => self.sheets.undo(),
            "redo" => self.sheets.redo(),
            "child" => self.add_child(),
            "sibling" => self.add_sibling(),
            "rename" => self.editing = topic(self.root(), &self.selected).map(title),
            "delete" => self.delete(),
            "fold" => self.toggle_fold(),
            "color" => self.set_color(text),
            "note" => self.set(
                "notes",
                filled.map(|text| json!({ "plain": { "content": text } })),
            ),
            "link" => self.set("href", filled.map(|text| json!(text))),
            "both" => self.set_both_sides(value == true),
            "fit" => self.fitted = false,
            "zoom" => self.view.zoom_middle(value.as_f64().unwrap_or(1.0) as f32),
            "page" => {
                let last = self
                    .sheets
                    .get()
                    .as_array()
                    .map_or(0, |sheets| sheets.len() - 1);
                self.sheet = (value.as_u64().unwrap_or(0) as usize).min(last);
                self.selected.clear();
                self.fitted = false;
            }
            "add-page" => {
                let count = self.sheets.get().as_array().map_or(0, Vec::len);
                self.sheets.edit(|sheets| {
                    sheets
                        .as_array_mut()
                        .into_iter()
                        .for_each(|sheets| sheets.push(new_sheet(&sheet_name(count + 1))))
                });
                self.sheet = count;
                self.selected.clear();
                self.fitted = false;
            }
            _ => {}
        }
    }

    fn state(&self) -> Value {
        let topic = topic(self.root(), &self.selected).unwrap_or(&Value::Null);
        json!({
            "zoom": self.view.zoom,
            "anchor": self.anchor.map(crate::rect_json),
            "root": self.selected.is_empty(),
            "parent": !children(topic).is_empty(),
            "note": topic["notes"]["plain"]["content"].as_str().unwrap_or_default().trim_end(),
            "link": topic["href"].as_str().unwrap_or_default(),
            "color": topic["style"]["properties"]["svg:fill"].as_str().unwrap_or_default(),
            "both": on_the_right(self.root()) < children(self.root()).len() || self.root()["structureClass"].as_str().is_none_or(|class| class.contains(".map")),
            "page": self.sheet,
            "pages": self.sheets.get().as_array().into_iter().flatten().map(title).collect::<Vec<_>>(),
        })
    }

    fn is_dirty(&self) -> bool {
        self.original.is_none() || self.sheets.is_dirty()
    }
}

/// The original archive with a new `content.json`; every other entry is copied as it is.
fn write(original: Option<&[u8]>, content: &[u8]) -> zip::result::ZipResult<Vec<u8>> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    out.start_file(CONTENT, options)?;
    out.write_all(content)?;
    if let Some(original) = original {
        let mut archive = ZipArchive::new(Cursor::new(original))?;
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index)?;
            if entry.name()? != CONTENT {
                out.raw_copy_file(entry)?;
            }
        }
    } else {
        let mut entries = Map::new();
        entries.insert(CONTENT.into(), json!({}));
        entries.insert("metadata.json".into(), json!({}));
        for (name, value) in [
            (
                "metadata.json",
                json!({ "creator": { "name": "Rusty Office", "version": env!("CARGO_PKG_VERSION") } }),
            ),
            ("manifest.json", json!({ "file-entries": entries })),
        ] {
            out.start_file(name, options)?;
            out.write_all(value.to_string().as_bytes())?;
        }
    }
    Ok(out.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MindMap {
        let mut map = MindMap::open(&[]).unwrap();
        for name in ["가", "나", "다"] {
            map.selected.clear();
            map.add_child();
            map.rename(name);
        }
        map
    }

    fn titles(map: &MindMap, path: &[usize]) -> Vec<String> {
        children(topic(map.root(), path).unwrap())
            .iter()
            .map(title)
            .collect()
    }

    #[test]
    fn a_saved_map_keeps_topics_unknown_keys_and_other_entries() {
        let mut map = sample();
        map.edit(|root| root["vendorKey"] = json!({ "keep": [1, 2] }));
        let first = map.save().unwrap();
        let mut archive = ZipWriter::new_append(Cursor::new(first)).unwrap();
        archive
            .start_file("resources/picture.png", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"picture").unwrap();
        let bytes = archive.finish().unwrap().into_inner();

        let mut opened = MindMap::open(&bytes).unwrap();
        assert!(!opened.is_dirty());
        assert_eq!(
            opened.save().unwrap(),
            bytes,
            "an unchanged file stays as it was"
        );
        opened.selected = vec![0];
        opened.rename("바뀜");
        let saved = opened.save().unwrap();
        let again = MindMap::open(&saved).unwrap();
        assert_eq!(titles(&again, &[]), ["바뀜", "나", "다"]);
        assert_eq!(again.root()["vendorKey"], json!({ "keep": [1, 2] }));
        let mut picture = String::new();
        ZipArchive::new(Cursor::new(saved))
            .unwrap()
            .by_name("resources/picture.png")
            .unwrap()
            .read_to_string(&mut picture)
            .unwrap();
        assert_eq!(picture, "picture");
    }

    #[test]
    fn a_branch_moves_under_a_later_sibling_but_not_under_itself() {
        let mut map = sample();
        map.move_to(&[0], &[2]);
        assert_eq!(titles(&map, &[]), ["나", "다"]);
        assert_eq!(titles(&map, &[1]), ["가"]);
        assert_eq!(map.selected, [1, 0]);
        map.move_to(&[1], &[1, 0]);
        assert_eq!(titles(&map, &[]), ["나", "다"]);
        map.sheets.undo();
        assert_eq!(titles(&map, &[]), ["가", "나", "다"]);
    }

    #[test]
    fn summaries_follow_their_topics() {
        let mut map = sample();
        map.edit(|root| {
            root["summaries"] = json!([{ "id": "s", "range": "(1,2)", "topicId": "t" }]);
            root["children"]["summary"] = json!([{ "id": "t", "title": "요약" }]);
        });
        map.selected = vec![0];
        map.delete();
        assert_eq!(map.root()["summaries"][0]["range"], "(0,1)");
        for _ in 0..2 {
            map.selected = vec![0];
            map.delete();
        }
        assert_eq!(map.root()["summaries"], json!([]));
        assert_eq!(map.root()["children"]["summary"], json!([]));
    }

    #[test]
    fn editing_adds_no_empty_keys() {
        let mut map = sample();
        map.selected = vec![1];
        map.delete();
        assert!(!map.root().to_string().contains("null"), "{}", map.root());
    }

    #[test]
    fn branches_go_to_both_sides_and_colours_come_off_cleanly() {
        let mut map = sample();
        assert_eq!(on_the_right(map.root()), 2);
        map.selected.clear();
        map.navigate(Key::ArrowLeft);
        assert_eq!(map.selected, [2], "the third branch is on the left");
        map.navigate(Key::ArrowRight);
        assert!(map.selected.is_empty());
        map.set_both_sides(false);
        assert_eq!(on_the_right(map.root()), 3);
        map.set_color("#FFEEDD");
        assert_eq!(map.root()["style"]["properties"]["svg:fill"], "#FFEEDD");
        map.set_color("");
        assert!(map.root().get("style").is_none());
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(MindMap::open(b"not a zip").is_err());
        assert!(MindMap::open(&write(None, b"[]").unwrap()).is_err());
        assert!(
            MindMap::open(&write(None, br#"[{"rootTopic":{"title":"no id"}}]"#).unwrap()).is_err()
        );
    }
}
