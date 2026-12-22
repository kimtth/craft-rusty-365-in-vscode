//! Whiteboards (`.whiteboard`). The file format and its checks are the IeumOffice whiteboard
//! engine's; this module draws the board and edits it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CursorIcon, FontFamily, FontId, Key, Modifiers, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, TextEdit, TextureHandle, Ui, Vec2, pos2, vec2,
};
use serde_json::{Map, Value, json};
use whiteboard_engine::model::{
    BoardDocument, BoardObject, ConnectorEnd, ConnectorHead, ConnectorProps, ConnectorRouting,
    ImageProps, LineStyle, LinkProps, ObjectKind, PageBackground, ShapeKind, ShapeProps,
    StickerProps, StickyProps, StrokeProps, StrokeTool, TextProps, create_new_board,
};
use whiteboard_engine::ordering::order_between;
use whiteboard_engine::rich_text::{RichText, TextAlign, plain_to_rich_text, rich_text_to_plain};
use whiteboard_engine::table::{TableProps, new_table_props, table_cell_key};
use whiteboard_engine::zip_io::WhiteboardArchive;

use crate::canvas::{View, color, hex, ink_on};
use crate::history::History;
use crate::markdown::bold;
use crate::theme::{accent, desk};
use crate::{Editor, say};

const HANDLE: f32 = 10.0;
const MIN_SIZE: f32 = 8.0;
const YELLOW: Color32 = Color32::from_rgb(253, 230, 138);
const INK: Color32 = Color32::from_rgb(31, 41, 55);

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Sticky,
    Text,
    Shape(ShapeKind),
    Connector,
    Pen,
    Highlighter,
    Table,
    Eraser,
}

/// The page's names for the tools.
const TOOLS: [(&str, Tool); 16] = [
    ("select", Tool::Select),
    ("sticky", Tool::Sticky),
    ("text", Tool::Text),
    ("connector", Tool::Connector),
    ("pen", Tool::Pen),
    ("highlighter", Tool::Highlighter),
    ("table", Tool::Table),
    ("eraser", Tool::Eraser),
    ("rectangle", Tool::Shape(ShapeKind::Rectangle)),
    ("rounded", Tool::Shape(ShapeKind::RoundedRectangle)),
    ("ellipse", Tool::Shape(ShapeKind::Ellipse)),
    ("triangle", Tool::Shape(ShapeKind::Triangle)),
    ("diamond", Tool::Shape(ShapeKind::Diamond)),
    ("star", Tool::Shape(ShapeKind::Star)),
    ("bubble", Tool::Shape(ShapeKind::SpeechBubble)),
    ("arrow", Tool::Shape(ShapeKind::BlockArrow)),
];

enum Drag {
    Move,
    Resize,
    Draw(Vec<[f64; 3]>),
    Create(Pos2),
    Pan,
}

struct Editing {
    id: String,
    /// The table cell being edited.
    cell: Option<String>,
    text: String,
}

pub struct Board {
    archive: WhiteboardArchive,
    document: History<BoardDocument>,
    /// Not in a file yet.
    new: bool,
    page: usize,
    tool: Tool,
    /// For notes and shapes; the pen and the marker have their own colours.
    color: Color32,
    pen: Color32,
    marker: Color32,
    selected: Vec<String>,
    drag: Option<(Drag, BoardDocument)>,
    editing: Option<Editing>,
    textures: HashMap<String, TextureHandle>,
    view: View,
    fitted: bool,
    error: Option<String>,
    dropped: Dropped,
    /// Where the selection is on screen, for the page's floating tools.
    anchor: Option<Rect>,
}

/// Files dropped on the board, with their places, once they are read.
type Dropped = Rc<RefCell<Vec<(Pos2, Result<Vec<u8>, String>)>>>;

/// A browser reads a dropped file after the drop, so the bytes arrive in a later frame.
fn read_dropped(file: egui::DroppedFileHandle, at: Pos2, dropped: Dropped, ctx: egui::Context) {
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let bytes = file.bytes_async().await;
        dropped.borrow_mut().push((at, bytes));
        ctx.request_repaint();
    });
    #[cfg(not(target_arch = "wasm32"))]
    {
        dropped.borrow_mut().push((at, file.bytes()));
        ctx.request_repaint();
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn props<T: serde::de::DeserializeOwned>(object: &BoardObject) -> Option<T> {
    serde_json::from_value(object.props.clone()).ok()
}

fn bounds(object: &BoardObject) -> Rect {
    Rect::from_min_size(
        pos2(object.x as f32, object.y as f32),
        vec2(object.width as f32, object.height as f32),
    )
}

fn end_position(document: &BoardDocument, end: &ConnectorEnd, toward: Pos2) -> Pos2 {
    match end {
        ConnectorEnd::Point { x, y } => pos2(*x as f32, *y as f32),
        ConnectorEnd::Anchor {
            object_id,
            anchor_x,
            anchor_y,
        } => {
            let Some(rect) = document
                .objects
                .iter()
                .find(|object| object.id == *object_id)
                .map(bounds)
            else {
                return toward;
            };
            match (anchor_x, anchor_y) {
                (Some(x), Some(y)) => rect.lerp_inside(vec2(*x as f32, *y as f32)),
                _ => edge_point(rect, toward),
            }
        }
    }
}

/// Where the line from the middle of `rect` to `toward` leaves the rectangle.
fn edge_point(rect: Rect, toward: Pos2) -> Pos2 {
    let direction = toward - rect.center();
    if rect.contains(toward) || direction == Vec2::ZERO {
        return rect.center();
    }
    let scale =
        (rect.width() / 2.0 / direction.x.abs()).min(rect.height() / 2.0 / direction.y.abs());
    rect.center() + direction * scale
}

/// The points of a connector in board coordinates.
fn connector_path(document: &BoardDocument, props: &ConnectorProps) -> Vec<Pos2> {
    let middle = |end: &ConnectorEnd| match end {
        ConnectorEnd::Point { x, y } => pos2(*x as f32, *y as f32),
        ConnectorEnd::Anchor { object_id, .. } => document
            .objects
            .iter()
            .find(|object| object.id == *object_id)
            .map_or(Pos2::ZERO, |object| bounds(object).center()),
    };
    let waypoints: Vec<_> = props
        .waypoints
        .iter()
        .flatten()
        .map(|point| pos2(point.x as f32, point.y as f32))
        .collect();
    let start = end_position(
        document,
        &props.start,
        waypoints
            .first()
            .copied()
            .unwrap_or_else(|| middle(&props.end)),
    );
    let end = end_position(
        document,
        &props.end,
        waypoints
            .last()
            .copied()
            .unwrap_or_else(|| middle(&props.start)),
    );
    let mut path = vec![start];
    if !waypoints.is_empty() {
        path.extend(waypoints);
    } else if props.routing == ConnectorRouting::Elbow {
        let turn = (start.x + end.x) / 2.0;
        path.extend([pos2(turn, start.y), pos2(turn, end.y)]);
    } else if props.routing == ConnectorRouting::Curved {
        let bend = vec2((end.x - start.x) / 2.0, 0.0);
        let curve = egui::epaint::CubicBezierShape::from_points_stroke(
            [start, start + bend, end - bend, end],
            false,
            Color32::TRANSPARENT,
            Stroke::NONE,
        );
        path.extend((1..16).map(|step| curve.sample(step as f32 / 16.0)));
    }
    path.push(end);
    path
}

fn distance_to_path(point: Pos2, path: &[Pos2]) -> f32 {
    path.windows(2)
        .map(|pair| {
            let line = pair[1] - pair[0];
            let along = if line.length_sq() == 0.0 {
                0.0
            } else {
                ((point - pair[0]).dot(line) / line.length_sq()).clamp(0.0, 1.0)
            };
            (point - (pair[0] + line * along)).length()
        })
        .fold(f32::INFINITY, f32::min)
}

fn stroke_points(props: &StrokeProps) -> Vec<Pos2> {
    props
        .points
        .iter()
        .map(|point| pos2(point[0] as f32, point[1] as f32))
        .collect()
}

fn hits(document: &BoardDocument, object: &BoardObject, point: Pos2, slack: f32) -> bool {
    match object.kind {
        ObjectKind::Connector => props(object).is_some_and(|props| {
            distance_to_path(point, &connector_path(document, &props)) < slack
        }),
        ObjectKind::Stroke => props::<StrokeProps>(object).is_some_and(|props| {
            let points = stroke_points(&props);
            distance_to_path(point, &points) < slack + props.width as f32 / 2.0
                || points.len() == 1 && points[0].distance(point) < slack
        }),
        _ => bounds(object).contains(point),
    }
}

fn move_object(object: &mut BoardObject, by: Vec2) {
    object.x += f64::from(by.x);
    object.y += f64::from(by.y);
    match object.kind {
        ObjectKind::Stroke => {
            if let Some(mut stroke) = props::<StrokeProps>(object) {
                for point in &mut stroke.points {
                    point[0] += f64::from(by.x);
                    point[1] += f64::from(by.y);
                }
                object.props = json!(stroke);
            }
        }
        ObjectKind::Connector => {
            if let Some(mut connector) = props::<ConnectorProps>(object) {
                for end in [&mut connector.start, &mut connector.end] {
                    if let ConnectorEnd::Point { x, y } = end {
                        *x += f64::from(by.x);
                        *y += f64::from(by.y);
                    }
                }
                for point in connector.waypoints.iter_mut().flatten() {
                    point.x += f64::from(by.x);
                    point.y += f64::from(by.y);
                }
                object.props = json!(connector);
            }
        }
        _ => {}
    }
}

fn resize_object(object: &mut BoardObject, corner: Pos2) {
    let width = (f64::from(corner.x) - object.x).max(f64::from(MIN_SIZE));
    let height = (f64::from(corner.y) - object.y).max(f64::from(MIN_SIZE));
    if let Some(mut stroke) = (object.kind == ObjectKind::Stroke)
        .then(|| props::<StrokeProps>(object))
        .flatten()
    {
        for point in &mut stroke.points {
            point[0] = object.x + (point[0] - object.x) * width / object.width;
            point[1] = object.y + (point[1] - object.y) * height / object.height;
        }
        object.props = json!(stroke);
    }
    (object.width, object.height) = (width, height);
}

fn text_key(kind: ObjectKind) -> Option<&'static str> {
    match kind {
        ObjectKind::Sticky | ObjectKind::Text | ObjectKind::Shape => Some("text"),
        ObjectKind::Connector => Some("label"),
        _ => None,
    }
}

fn plain_text(object: &BoardObject) -> String {
    text_key(object.kind)
        .and_then(|key| serde_json::from_value::<RichText>(object.props[key].clone()).ok())
        .map(|text| rich_text_to_plain(&text))
        .unwrap_or_default()
}

impl Board {
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let archive = if bytes.is_empty() {
            WhiteboardArchive::from_new(create_new_board(new_id(), new_id(), String::new()))
        } else {
            WhiteboardArchive::open(bytes)
        }
        .map_err(|error| {
            format!(
                "{}: {error:?}",
                say(
                    "화이트보드를 열 수 없습니다",
                    "The whiteboard cannot be opened",
                    "ホワイトボードを開けません"
                )
            )
        })?;
        Ok(Self {
            document: History::new(archive.doc.clone()),
            new: bytes.is_empty(),
            archive,
            page: 0,
            tool: Tool::Select,
            color: YELLOW,
            pen: INK,
            marker: Color32::from_rgb(250, 204, 21),
            selected: Vec::new(),
            drag: None,
            editing: None,
            textures: HashMap::new(),
            view: View::default(),
            fitted: false,
            error: None,
            dropped: Dropped::default(),
            anchor: None,
        })
    }

    fn page_id(&self) -> String {
        let pages = &self.document.get().pages;
        pages[self.page.min(pages.len() - 1)].id.clone()
    }

    /// The objects of the page on screen, back to front.
    fn objects(&self) -> Vec<&BoardObject> {
        let page = self.page_id();
        let mut objects: Vec<_> = self
            .document
            .get()
            .objects
            .iter()
            .filter(|object| object.page_id == page)
            .collect();
        objects.sort_by(|a, b| a.order_key.cmp(&b.order_key));
        objects
    }

    fn hit(&self, point: Pos2) -> Option<&BoardObject> {
        let slack = 6.0 / self.view.zoom;
        self.objects()
            .into_iter()
            .rev()
            .find(|object| hits(self.document.get(), object, point, slack))
    }

    fn add(&mut self, kind: ObjectKind, rect: Rect, props: Value) -> String {
        let id = new_id();
        let top = self.objects().last().map(|object| object.order_key.clone());
        let object = BoardObject {
            id: id.clone(),
            page_id: self.page_id(),
            kind,
            order_key: order_between(top.as_deref(), None),
            x: f64::from(rect.min.x),
            y: f64::from(rect.min.y),
            width: f64::from(rect.width().max(MIN_SIZE)),
            height: f64::from(rect.height().max(MIN_SIZE)),
            rotation: 0.0,
            group_id: None,
            props,
            extra: Map::new(),
        };
        self.document.edit(|document| document.objects.push(object));
        self.selected = vec![id.clone()];
        id
    }

    fn delete(&mut self, ids: &[String]) {
        self.document.edit(|document| {
            let gone = |end: &ConnectorEnd| matches!(end, ConnectorEnd::Anchor { object_id, .. } if ids.contains(object_id));
            document.objects.retain(|object| {
                let loose = object.kind == ObjectKind::Connector && props::<ConnectorProps>(object).is_some_and(|props| gone(&props.start) || gone(&props.end));
                !loose && !ids.contains(&object.id)
            });
        });
        self.selected.clear();
    }

    /// Brings the selection in front of everything, or sends it behind.
    fn reorder(&mut self, front: bool) {
        let objects = self.objects();
        let edge = if front {
            objects.last()
        } else {
            objects.first()
        }
        .map(|object| object.order_key.clone());
        let selected = self.selected.clone();
        self.document.edit(|document| {
            let mut edge = edge;
            for object in document
                .objects
                .iter_mut()
                .filter(|object| selected.contains(&object.id))
            {
                let key = if front {
                    order_between(edge.as_deref(), None)
                } else {
                    order_between(None, edge.as_deref())
                };
                object.order_key.clone_from(&key);
                edge = Some(key);
            }
        });
    }

    fn recolor(&mut self, chosen: Color32) {
        *match self.tool {
            Tool::Pen => &mut self.pen,
            Tool::Highlighter => &mut self.marker,
            _ => &mut self.color,
        } = chosen;
        let (selected, value) = (self.selected.clone(), hex(chosen));
        self.document.edit(|document| {
            for object in document
                .objects
                .iter_mut()
                .filter(|object| selected.contains(&object.id))
            {
                let key = match object.kind {
                    ObjectKind::Shape => "fill",
                    ObjectKind::Sticky
                    | ObjectKind::Text
                    | ObjectKind::Connector
                    | ObjectKind::Stroke => "color",
                    _ => continue,
                };
                object.props[key] = json!(value);
            }
        });
    }

    fn add_image(&mut self, bytes: Vec<u8>, at: Pos2) {
        let id = new_id();
        match self.archive.add_image_resource(id.clone(), bytes) {
            Ok(meta) => {
                let scale = (600.0 / meta.width.max(meta.height) as f32).min(1.0);
                let size = vec2(meta.width as f32, meta.height as f32) * scale;
                self.document.live().resources.insert(id.clone(), meta);
                self.add(
                    ObjectKind::Image,
                    Rect::from_min_size(at, size),
                    json!(ImageProps {
                        resource_id: id,
                        alt: None
                    }),
                );
            }
            Err(error) => {
                self.error = Some(format!(
                    "{}: {error:?}",
                    say(
                        "그림을 넣을 수 없습니다",
                        "The picture cannot be added",
                        "画像を追加できません"
                    )
                ))
            }
        }
    }

    fn start_editing(&mut self, point: Pos2) {
        let Some(object) = self.hit(point) else {
            return;
        };
        let editing = if object.kind == ObjectKind::Table {
            let Some(table) = props::<TableProps>(object) else {
                return;
            };
            let Some((_, key)) = table_cells(&table, bounds(object))
                .into_iter()
                .find(|(rect, _)| rect.contains(point))
            else {
                return;
            };
            Editing {
                id: object.id.clone(),
                text: table
                    .cells
                    .get(&key)
                    .map(rich_text_to_plain)
                    .unwrap_or_default(),
                cell: Some(key),
            }
        } else if text_key(object.kind).is_some() {
            Editing {
                id: object.id.clone(),
                cell: None,
                text: plain_text(object),
            }
        } else {
            return;
        };
        self.selected = vec![editing.id.clone()];
        self.editing = Some(editing);
    }

    fn finish_editing(&mut self) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        let Some(object) = self
            .document
            .get()
            .objects
            .iter()
            .find(|object| object.id == editing.id)
        else {
            return;
        };
        // Text that did not change keeps its letter formats.
        let unchanged = match &editing.cell {
            Some(cell) => props::<TableProps>(object).is_some_and(|table| {
                table
                    .cells
                    .get(cell)
                    .map(rich_text_to_plain)
                    .unwrap_or_default()
                    == editing.text
            }),
            None => plain_text(object) == editing.text,
        };
        if unchanged {
            return;
        }
        self.document.edit(|document| {
            let Some(object) = document
                .objects
                .iter_mut()
                .find(|object| object.id == editing.id)
            else {
                return;
            };
            let text = json!(plain_to_rich_text(&editing.text));
            match &editing.cell {
                Some(cell) => object.props["cells"][cell] = text,
                None => object.props[text_key(object.kind).unwrap_or("text")] = text,
            }
        });
    }

    fn keys(&mut self, ui: &Ui) {
        if self.editing.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let press = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
        if press(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || press(Modifiers::COMMAND, Key::Y)
        {
            self.document.redo();
        } else if press(Modifiers::COMMAND, Key::Z) {
            self.document.undo();
        } else if press(Modifiers::COMMAND, Key::A) {
            self.selected = self
                .objects()
                .iter()
                .map(|object| object.id.clone())
                .collect();
        } else if press(Modifiers::COMMAND, Key::D) {
            self.duplicate();
        } else if (press(Modifiers::NONE, Key::Delete) || press(Modifiers::NONE, Key::Backspace))
            && !self.selected.is_empty()
        {
            self.delete(&self.selected.clone());
        } else if press(Modifiers::NONE, Key::Escape) {
            self.tool = Tool::Select;
            self.selected.clear();
        }
        for (key, by) in [
            (Key::ArrowLeft, vec2(-5.0, 0.0)),
            (Key::ArrowRight, vec2(5.0, 0.0)),
            (Key::ArrowUp, vec2(0.0, -5.0)),
            (Key::ArrowDown, vec2(0.0, 5.0)),
        ] {
            if !self.selected.is_empty() && press(Modifiers::NONE, key) {
                let selected = self.selected.clone();
                self.document.edit(|document| {
                    document
                        .objects
                        .iter_mut()
                        .filter(|object| selected.contains(&object.id))
                        .for_each(|object| move_object(object, by));
                });
            }
        }
    }

    fn duplicate(&mut self) {
        let copies: Vec<_> = self
            .objects()
            .into_iter()
            .filter(|object| self.selected.contains(&object.id))
            .cloned()
            .collect();
        let mut top = self.objects().last().map(|object| object.order_key.clone());
        let mut ids = Vec::new();
        self.document.edit(|document| {
            for mut copy in copies {
                copy.id = new_id();
                copy.order_key = order_between(top.as_deref(), None);
                top = Some(copy.order_key.clone());
                move_object(&mut copy, vec2(20.0, 20.0));
                ids.push(copy.id.clone());
                document.objects.push(copy);
            }
        });
        self.selected = ids;
    }

    fn add_page(&mut self) {
        self.document.edit(|document| {
            let mut page = document.pages[document.pages.len() - 1].clone();
            page.id = new_id();
            page.title.clear();
            page.order_key = order_between(Some(&page.order_key), None);
            page.background = PageBackground::Solid {
                color: "#FFFFFF".into(),
            };
            document.pages.push(page);
        });
        self.show_page(self.document.get().pages.len() - 1);
    }

    fn show_page(&mut self, page: usize) {
        self.page = page.min(self.document.get().pages.len() - 1);
        self.selected.clear();
        self.fitted = false;
    }

    fn board(&mut self, ui: &mut Ui) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let area = response.rect;
        if !self.fitted || self.view.outgrown(area) {
            let content = self
                .objects()
                .iter()
                .fold(Rect::NOTHING, |all, object| all.union(bounds(object)));
            let page = &self.document.get().pages[self.page];
            let fallback =
                Rect::from_min_size(Pos2::ZERO, vec2(page.width as f32, page.height as f32));
            self.view.fit(
                area,
                if content.is_positive() {
                    content
                } else {
                    fallback
                },
            );
            self.fitted = true;
        }
        if self.editing.is_none() {
            self.view.handle(ui, area, &response);
        }
        self.pointer(ui, area, &response);
        for file in ui.input(|input| input.raw.dropped_files.clone()) {
            let at = self
                .view
                .to_world(area, response.hover_pos().unwrap_or(area.center()));
            read_dropped(file, at, self.dropped.clone(), ui.ctx().clone());
        }
        let dropped = std::mem::take(&mut *self.dropped.borrow_mut());
        for (at, file) in dropped {
            match file {
                Ok(bytes) => self.add_image(bytes, at),
                Err(error) => {
                    self.error = Some(format!(
                        "{}: {error}",
                        say(
                            "그림을 읽을 수 없습니다",
                            "The picture cannot be read",
                            "画像を読めません"
                        )
                    ))
                }
            }
        }
        self.paint(ui, area, &painter);
        self.text_editor(ui, area);
        if self.tool != Tool::Select && response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
    }

    fn pointer(&mut self, ui: &Ui, area: Rect, response: &egui::Response) {
        let Some(screen) = response.interact_pointer_pos() else {
            return;
        };
        let point = self.view.to_world(area, screen);
        if (response.clicked() || response.drag_started()) && self.editing.is_some() {
            self.finish_editing();
        }
        if response.double_clicked() && self.tool == Tool::Select {
            self.start_editing(point);
            return;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let pressed = ui
                .input(|input| input.pointer.press_origin())
                .map_or(point, |origin| self.view.to_world(area, origin));
            let drag = self.begin_drag(pressed);
            self.drag = Some((drag, self.document.get().clone()));
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            self.continue_drag(point, response.drag_delta());
        }
        if response.drag_stopped() {
            self.end_drag(point);
        } else if response.clicked() {
            self.click(ui, point);
        }
    }

    fn begin_drag(&mut self, point: Pos2) -> Drag {
        match self.tool {
            Tool::Pen | Tool::Highlighter => {
                Drag::Draw(vec![[f64::from(point.x), f64::from(point.y), 0.5]])
            }
            Tool::Select => {
                if let [only] = self.selected.as_slice()
                    && let Some(object) = self
                        .document
                        .get()
                        .objects
                        .iter()
                        .find(|object| object.id == *only)
                    && object.kind != ObjectKind::Connector
                    && bounds(object).max.distance(point) < HANDLE * 1.5 / self.view.zoom
                {
                    return Drag::Resize;
                }
                match self.hit(point).map(|object| object.id.clone()) {
                    Some(id) => {
                        if !self.selected.contains(&id) {
                            self.selected = vec![id];
                        }
                        Drag::Move
                    }
                    None => Drag::Pan,
                }
            }
            _ => Drag::Create(point),
        }
    }

    fn continue_drag(&mut self, point: Pos2, delta: Vec2) {
        let by = delta / self.view.zoom;
        if self.tool == Tool::Eraser {
            if let Some(id) = self.hit(point).map(|object| object.id.clone()) {
                self.delete(&[id]);
            }
            return;
        }
        match &mut self.drag {
            Some((Drag::Pan, _)) => self.view.pan(delta),
            Some((Drag::Draw(points), _)) => {
                points.push([f64::from(point.x), f64::from(point.y), 0.5])
            }
            Some((Drag::Move, _)) => {
                let selected = &self.selected;
                self.document
                    .live()
                    .objects
                    .iter_mut()
                    .filter(|object| selected.contains(&object.id))
                    .for_each(|object| move_object(object, by));
            }
            Some((Drag::Resize, _)) => {
                let selected = &self.selected;
                self.document
                    .live()
                    .objects
                    .iter_mut()
                    .filter(|object| selected.contains(&object.id))
                    .for_each(|object| resize_object(object, point));
            }
            _ => {}
        }
    }

    fn end_drag(&mut self, point: Pos2) {
        let Some((drag, before)) = self.drag.take() else {
            return;
        };
        match drag {
            Drag::Pan => {}
            Drag::Move | Drag::Resize => self.document.push(before),
            Drag::Draw(points) => {
                let marker = self.tool == Tool::Highlighter;
                let positions: Vec<_> = points
                    .iter()
                    .map(|point| pos2(point[0] as f32, point[1] as f32))
                    .collect();
                let stroke = StrokeProps {
                    tool: if marker {
                        StrokeTool::Highlighter
                    } else {
                        StrokeTool::Pen
                    },
                    color: hex(if marker { self.marker } else { self.pen }),
                    width: if marker { 18.0 } else { 4.0 },
                    opacity: if marker { 0.4 } else { 1.0 },
                    points,
                };
                self.add(
                    ObjectKind::Stroke,
                    Rect::from_points(&positions),
                    json!(stroke),
                );
                self.selected.clear();
            }
            Drag::Create(start) if self.tool == Tool::Connector => self.connect(start, point),
            Drag::Create(start) => self.create(Rect::from_two_pos(start, point)),
        }
    }

    fn click(&mut self, ui: &Ui, point: Pos2) {
        match self.tool {
            Tool::Select => {
                let hit = self.hit(point).map(|object| object.id.clone());
                if !ui.input(|input| input.modifiers.shift) {
                    self.selected.clear();
                }
                match hit {
                    Some(id) if self.selected.contains(&id) => {
                        self.selected.retain(|other| *other != id)
                    }
                    Some(id) => self.selected.push(id),
                    None => {}
                }
            }
            Tool::Eraser => {
                if let Some(id) = self.hit(point).map(|object| object.id.clone()) {
                    self.delete(&[id]);
                }
            }
            Tool::Connector | Tool::Pen | Tool::Highlighter => {}
            Tool::Text => self.create(Rect::from_min_size(point, vec2(240.0, 40.0))),
            Tool::Table => self.create(Rect::from_min_size(point, vec2(420.0, 140.0))),
            _ => self.create(Rect::from_center_size(point, vec2(180.0, 140.0))),
        }
    }

    fn create(&mut self, rect: Rect) {
        let fill = hex(self.color);
        let (kind, value) = match self.tool {
            Tool::Sticky => (
                ObjectKind::Sticky,
                json!(StickyProps {
                    color: fill,
                    text: RichText::default(),
                    font_size: Some(18.0),
                    align: None
                }),
            ),
            Tool::Text => (
                ObjectKind::Text,
                json!(TextProps {
                    text: RichText::default(),
                    font_size: Some(24.0),
                    color: Some("#1F2937".into()),
                    align: None,
                    background: None,
                    border_color: None
                }),
            ),
            Tool::Shape(shape) => (
                ObjectKind::Shape,
                json!(ShapeProps {
                    shape,
                    fill,
                    stroke: "#1F2937".into(),
                    stroke_width: 2.0,
                    line_style: None,
                    text: RichText::default(),
                    font_size: Some(18.0),
                    align: Some(TextAlign::Center)
                }),
            ),
            Tool::Table => match new_table_props(3, 3, true) {
                Ok(table) => (ObjectKind::Table, json!(table)),
                Err(_) => return,
            },
            _ => return,
        };
        let id = self.add(kind, rect, value);
        self.tool = Tool::Select;
        if text_key(kind).is_some() {
            self.editing = Some(Editing {
                id,
                cell: None,
                text: String::new(),
            });
        }
    }

    fn connect(&mut self, start: Pos2, end: Pos2) {
        let attach = |board: &Self, point: Pos2| {
            let target = board.hit(point).filter(|object| {
                !matches!(object.kind, ObjectKind::Connector | ObjectKind::Stroke)
            });
            match target {
                Some(object) => ConnectorEnd::Anchor {
                    object_id: object.id.clone(),
                    anchor_x: None,
                    anchor_y: None,
                },
                None => ConnectorEnd::Point {
                    x: f64::from(point.x),
                    y: f64::from(point.y),
                },
            }
        };
        let connector = ConnectorProps {
            start: attach(self, start),
            end: attach(self, end),
            routing: ConnectorRouting::Straight,
            start_head: ConnectorHead::None,
            end_head: ConnectorHead::Arrow,
            color: "#1F2937".into(),
            stroke_width: 2.0,
            line_style: LineStyle::Solid,
            label: None,
            waypoints: None,
        };
        self.add(
            ObjectKind::Connector,
            Rect::from_two_pos(start, end),
            json!(connector),
        );
        self.tool = Tool::Select;
    }

    fn texture(&mut self, ui: &Ui, resource: &str) -> Option<TextureHandle> {
        if let Some(texture) = self.textures.get(resource) {
            return Some(texture.clone());
        }
        let picture = image::load_from_memory(self.archive.resources.get(resource)?)
            .ok()?
            .thumbnail(2048, 2048)
            .to_rgba8();
        let size = [picture.width() as usize, picture.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw());
        let texture = ui
            .ctx()
            .load_texture(resource, pixels, egui::TextureOptions::LINEAR);
        self.textures.insert(resource.to_owned(), texture.clone());
        Some(texture)
    }

    fn paint(&mut self, ui: &Ui, area: Rect, painter: &egui::Painter) {
        let page =
            self.document.get().pages[self.page.min(self.document.get().pages.len() - 1)].clone();
        painter.rect_filled(area, 0.0, desk(ui));
        let paper = self.view.rect(
            area,
            Rect::from_min_size(Pos2::ZERO, vec2(page.width as f32, page.height as f32)),
        );
        match &page.background {
            PageBackground::Solid { color: fill } | PageBackground::Grid { color: fill, .. } => {
                painter.rect_filled(paper, 0.0, color(fill).unwrap_or(Color32::WHITE));
            }
            PageBackground::Image { resource_id, .. } => {
                if let Some(texture) = self.texture(ui, resource_id) {
                    painter.image(texture.id(), paper, FULL, Color32::WHITE);
                }
            }
        }
        if matches!(page.background, PageBackground::Grid { .. }) && self.view.zoom > 0.25 {
            let step = 40.0 * self.view.zoom;
            for column in 1..(page.width / 40.0) as usize {
                for row in 1..(page.height / 40.0) as usize {
                    painter.circle_filled(
                        paper.min + vec2(column as f32, row as f32) * step,
                        1.0,
                        Color32::from_gray(190),
                    );
                }
            }
        }
        let objects: Vec<_> = self.objects().into_iter().cloned().collect();
        for object in &objects {
            self.paint_object(ui, area, painter, object);
        }
        if let Some((Drag::Draw(points), _)) = &self.drag {
            let line = points
                .iter()
                .map(|point| {
                    self.view
                        .to_screen(area, pos2(point[0] as f32, point[1] as f32))
                })
                .collect();
            let marker = self.tool == Tool::Highlighter;
            let ink = if marker {
                self.marker.gamma_multiply(0.4)
            } else {
                self.pen
            };
            painter.add(Shape::line(
                line,
                Stroke::new(if marker { 18.0 } else { 4.0 } * self.view.zoom, ink),
            ));
        }
        let accent = accent(ui);
        self.anchor = None;
        for object in objects
            .iter()
            .filter(|object| self.selected.contains(&object.id))
        {
            if object.kind == ObjectKind::Connector {
                let path = props(object)
                    .map(|props| connector_path(self.document.get(), &props))
                    .unwrap_or_default();
                for end in [path.first(), path.last()].into_iter().flatten() {
                    painter.circle_filled(self.view.to_screen(area, *end), 5.0, accent);
                }
                continue;
            }
            let rect = self.view.rect(area, bounds(object)).expand(2.0);
            if self.drag.is_none() && self.editing.is_none() && area.intersects(rect) {
                self.anchor = Some(self.anchor.map_or(rect, |all| all.union(rect)));
            }
            painter.rect_stroke(rect, 2.0, Stroke::new(2.0, accent), StrokeKind::Outside);
            painter.rect_filled(
                Rect::from_center_size(rect.max, Vec2::splat(HANDLE)),
                2.0,
                accent,
            );
        }
    }

    fn paint_object(&mut self, ui: &Ui, area: Rect, painter: &egui::Painter, object: &BoardObject) {
        let zoom = self.view.zoom;
        let rect = self.view.rect(area, bounds(object));
        let editing = self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.id == object.id && editing.cell.is_none());
        let text = |text: &RichText,
                    size: Option<f64>,
                    ink: Color32,
                    align: Option<TextAlign>,
                    middle: bool| {
            if !editing {
                paint_text(
                    ui,
                    painter,
                    rect.shrink(8.0 * zoom),
                    text,
                    size.unwrap_or(18.0) as f32 * zoom,
                    ink,
                    align,
                    middle,
                );
            }
        };
        match object.kind {
            ObjectKind::Sticky => {
                let Some(note) = props::<StickyProps>(object) else {
                    return;
                };
                let fill = color(&note.color).unwrap_or(Color32::YELLOW);
                painter.rect_filled(
                    rect.translate(vec2(2.0, 3.0)),
                    2.0,
                    Color32::from_black_alpha(40),
                );
                painter.rect_filled(rect, 2.0, fill);
                text(&note.text, note.font_size, ink_on(fill), note.align, false);
            }
            ObjectKind::Text => {
                let Some(label) = props::<TextProps>(object) else {
                    return;
                };
                if let Some(fill) = label.background.as_deref().and_then(color) {
                    painter.rect_filled(rect, 2.0, fill);
                }
                if let Some(line) = label.border_color.as_deref().and_then(color) {
                    painter.rect_stroke(
                        rect,
                        2.0,
                        Stroke::new(1.5 * zoom, line),
                        StrokeKind::Inside,
                    );
                }
                text(
                    &label.text,
                    label.font_size,
                    label
                        .color
                        .as_deref()
                        .and_then(color)
                        .unwrap_or(Color32::BLACK),
                    label.align,
                    false,
                );
            }
            ObjectKind::Shape => {
                let Some(shape) = props::<ShapeProps>(object) else {
                    return;
                };
                let fill = color(&shape.fill).unwrap_or(Color32::TRANSPARENT);
                let line = Stroke::new(
                    shape.stroke_width as f32 * zoom,
                    color(&shape.stroke).unwrap_or(Color32::BLACK),
                );
                paint_shape(
                    painter,
                    rect,
                    shape.shape,
                    object.rotation as f32,
                    fill,
                    line,
                );
                text(
                    &shape.text,
                    shape.font_size,
                    ink_on(if fill.a() == 0 { Color32::WHITE } else { fill }),
                    shape.align.or(Some(TextAlign::Center)),
                    true,
                );
            }
            ObjectKind::Connector => {
                let Some(connector) = props::<ConnectorProps>(object) else {
                    return;
                };
                let path: Vec<_> = connector_path(self.document.get(), &connector)
                    .iter()
                    .map(|point| self.view.to_screen(area, *point))
                    .collect();
                let ink = color(&connector.color).unwrap_or(Color32::BLACK);
                let line = Stroke::new((connector.stroke_width as f32 * zoom).max(1.0), ink);
                match connector.line_style {
                    LineStyle::Solid => {
                        painter.add(Shape::line(path.clone(), line));
                    }
                    LineStyle::Dashed => {
                        painter.extend(Shape::dashed_line(&path, line, 10.0 * zoom, 6.0 * zoom));
                    }
                    LineStyle::Dotted => {
                        painter.extend(Shape::dotted_line(
                            &path,
                            ink,
                            6.0 * zoom,
                            line.width / 2.0,
                        ));
                    }
                }
                if let [first, second, ..] = path.as_slice() {
                    paint_head(
                        painter,
                        *first,
                        *first - *second,
                        connector.start_head,
                        line,
                    );
                }
                if let [.., before, last] = path.as_slice() {
                    paint_head(painter, *last, *last - *before, connector.end_head, line);
                }
                if let (Some(label), false) = (&connector.label, editing) {
                    let middle = path[path.len() / 2 - 1].lerp(path[path.len() / 2], 0.5);
                    let place = Rect::from_center_size(middle, vec2(200.0, 30.0) * zoom);
                    paint_text(
                        ui,
                        painter,
                        place,
                        label,
                        14.0 * zoom,
                        ink,
                        Some(TextAlign::Center),
                        true,
                    );
                }
            }
            ObjectKind::Stroke => {
                let Some(stroke) = props::<StrokeProps>(object) else {
                    return;
                };
                let ink = color(&stroke.color)
                    .unwrap_or(Color32::BLACK)
                    .gamma_multiply(stroke.opacity as f32);
                let points: Vec<_> = stroke_points(&stroke)
                    .iter()
                    .map(|point| self.view.to_screen(area, *point))
                    .collect();
                let width = stroke.width as f32 * zoom;
                if let [only] = points.as_slice() {
                    painter.circle_filled(*only, width / 2.0, ink);
                } else {
                    painter.add(Shape::line(points, Stroke::new(width, ink)));
                }
            }
            ObjectKind::Image => {
                let Some(picture) = props::<ImageProps>(object) else {
                    return;
                };
                match self.texture(ui, &picture.resource_id) {
                    Some(texture) => {
                        egui::Image::new(&texture)
                            .rotate(object.rotation.to_radians() as f32, Vec2::splat(0.5))
                            .paint_at(ui, rect);
                    }
                    None => {
                        painter.rect_stroke(
                            rect,
                            0.0,
                            Stroke::new(1.0, Color32::GRAY),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            ObjectKind::Table => {
                let Some(table) = props::<TableProps>(object) else {
                    return;
                };
                painter.rect_filled(rect, 0.0, Color32::WHITE);
                let header = table.row_ids.first().cloned().unwrap_or_default();
                for (cell, key) in table_cells(&table, bounds(object)) {
                    let cell = self.view.rect(area, cell);
                    let heading = table.header_row && key.starts_with(&format!("{header}:"));
                    let fill = if heading {
                        Color32::from_gray(235)
                    } else {
                        Color32::WHITE
                    };
                    painter.rect(
                        cell,
                        0.0,
                        fill,
                        Stroke::new(1.0, Color32::from_gray(150)),
                        StrokeKind::Middle,
                    );
                    let busy = self.editing.as_ref().is_some_and(|editing| {
                        editing.id == object.id && editing.cell.as_deref() == Some(&key)
                    });
                    if let (Some(value), false) = (table.cells.get(&key), busy) {
                        let size = table.font_size.unwrap_or(14.0) as f32 * zoom;
                        paint_text(
                            ui,
                            painter,
                            cell.shrink(5.0 * zoom),
                            value,
                            size,
                            Color32::from_gray(25),
                            None,
                            true,
                        );
                    }
                }
            }
            ObjectKind::Sticker => {
                let name = props::<StickerProps>(object)
                    .map(|sticker| sticker.sticker_id)
                    .unwrap_or_default();
                painter.rect(
                    rect,
                    6.0,
                    Color32::from_gray(245),
                    Stroke::new(1.0, Color32::GRAY),
                    StrokeKind::Inside,
                );
                text(
                    &plain_to_rich_text(&name),
                    Some(12.0),
                    Color32::from_gray(60),
                    Some(TextAlign::Center),
                    true,
                );
            }
            ObjectKind::Link => {
                let Some(link) = props::<LinkProps>(object) else {
                    return;
                };
                painter.rect(
                    rect,
                    6.0,
                    Color32::WHITE,
                    Stroke::new(1.0, Color32::GRAY),
                    StrokeKind::Inside,
                );
                text(
                    &plain_to_rich_text(&format!("{}\n{}", link.title, link.url)),
                    Some(14.0),
                    Color32::from_rgb(20, 80, 170),
                    None,
                    false,
                );
            }
        }
    }

    fn text_editor(&mut self, ui: &mut Ui, area: Rect) {
        let Some(editing) = &self.editing else { return };
        let Some(object) = self
            .document
            .get()
            .objects
            .iter()
            .find(|object| object.id == editing.id)
        else {
            self.editing = None;
            return;
        };
        let mut place = bounds(object);
        if let (Some(key), Some(table)) = (&editing.cell, props::<TableProps>(object)) {
            place = table_cells(&table, place)
                .into_iter()
                .find(|(_, cell)| cell == key)
                .map_or(place, |(rect, _)| rect);
        } else if object.kind == ObjectKind::Connector {
            place = Rect::from_center_size(place.center(), vec2(200.0, 32.0));
        }
        let rect = self.view.rect(area, place).shrink(2.0);
        let size = object.props["fontSize"].as_f64().unwrap_or(16.0) as f32 * self.view.zoom;
        if let Some(editing) = &mut self.editing {
            let edit = TextEdit::multiline(&mut editing.text)
                .font(FontId::proportional(size.max(8.0)))
                .desired_rows(1);
            ui.put(
                rect.expand2(vec2(0.0, (30.0 - rect.height()).max(0.0) / 2.0)),
                edit,
            )
            .request_focus();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.finish_editing();
        }
    }
}

const FULL: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// The rectangle and key of every cell.
fn table_cells(table: &TableProps, rect: Rect) -> Vec<(Rect, String)> {
    let count = table.col_ids.len();
    let widths = table
        .col_widths
        .clone()
        .filter(|widths| widths.len() == count)
        .unwrap_or_else(|| vec![1.0; count]);
    let total: f64 = widths.iter().sum();
    let height = rect.height() / table.row_ids.len() as f32;
    let mut cells = Vec::new();
    for (row, row_id) in table.row_ids.iter().enumerate() {
        let mut left = rect.left();
        for (column, column_id) in table.col_ids.iter().enumerate() {
            let width = (widths[column] / total) as f32 * rect.width();
            let cell = Rect::from_min_size(
                pos2(left, rect.top() + height * row as f32),
                vec2(width, height),
            );
            cells.push((cell, table_cell_key(row_id, column_id)));
            left += width;
        }
    }
    cells
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    text: &RichText,
    size: f32,
    ink: Color32,
    align: Option<TextAlign>,
    middle: bool,
) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = rect.width().max(1.0);
    job.halign = match align {
        Some(TextAlign::Center) => Align::Center,
        Some(TextAlign::Right) => Align::Max,
        _ => Align::Min,
    };
    for (index, paragraph) in text.paragraphs.iter().enumerate() {
        if index > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: FontId::proportional(size),
                    ..Default::default()
                },
            );
        }
        for run in &paragraph.runs {
            let on = |flag: Option<bool>| flag.unwrap_or(false);
            let family = if on(run.code) {
                FontFamily::Monospace
            } else if on(run.bold) {
                bold(ui)
            } else {
                FontFamily::Proportional
            };
            let ink = run.color.as_deref().and_then(color).unwrap_or(ink);
            let line = |flag| {
                if on(flag) {
                    Stroke::new(1.0, ink)
                } else {
                    Stroke::NONE
                }
            };
            let format = TextFormat {
                font_id: FontId::new(size, family),
                color: ink,
                italics: on(run.italic),
                underline: line(run.underline),
                strikethrough: line(run.strike),
                ..Default::default()
            };
            job.append(&run.text, 0.0, format);
        }
    }
    let x = match job.halign {
        Align::Center => rect.center().x,
        Align::Max => rect.right(),
        _ => rect.left(),
    };
    let galley = painter.layout_job(job);
    let top = if middle {
        (rect.center().y - galley.size().y / 2.0).max(rect.top())
    } else {
        rect.top()
    };
    painter
        .with_clip_rect(rect.expand(6.0).intersect(painter.clip_rect()))
        .galley(pos2(x, top), galley, ink);
}

fn paint_shape(
    painter: &egui::Painter,
    rect: Rect,
    kind: ShapeKind,
    degrees: f32,
    fill: Color32,
    line: Stroke,
) {
    let at = |x: f32, y: f32| rect.lerp_inside(vec2(x, y));
    let turn = |points: Vec<Pos2>| {
        let rotation = egui::emath::Rot2::from_angle(degrees.to_radians());
        points
            .into_iter()
            .map(|point| rect.center() + rotation * (point - rect.center()))
            .collect::<Vec<_>>()
    };
    let circle = |count: usize, radius: &dyn Fn(usize) -> f32| {
        (0..count)
            .map(|step| {
                let angle = step as f32 / count as f32 * std::f32::consts::TAU
                    - std::f32::consts::FRAC_PI_2;
                at(
                    0.5 + radius(step) * angle.cos(),
                    0.5 + radius(step) * angle.sin(),
                )
            })
            .collect::<Vec<_>>()
    };
    let points = match kind {
        ShapeKind::RoundedRectangle if degrees == 0.0 => {
            painter.rect(
                rect,
                rect.size().min_elem() * 0.15,
                fill,
                line,
                StrokeKind::Middle,
            );
            return;
        }
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle => {
            vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)]
        }
        ShapeKind::Ellipse => circle(64, &|_| 0.5),
        ShapeKind::Triangle => vec![at(0.5, 0.0), at(1.0, 1.0), at(0.0, 1.0)],
        ShapeKind::Diamond => vec![at(0.5, 0.0), at(1.0, 0.5), at(0.5, 1.0), at(0.0, 0.5)],
        ShapeKind::BlockArrow => {
            vec![
                at(0.0, 0.25),
                at(0.6, 0.25),
                at(0.6, 0.0),
                at(1.0, 0.5),
                at(0.6, 1.0),
                at(0.6, 0.75),
                at(0.0, 0.75),
            ]
        }
        ShapeKind::SpeechBubble => {
            vec![
                at(0.0, 0.0),
                at(1.0, 0.0),
                at(1.0, 0.75),
                at(0.4, 0.75),
                at(0.2, 1.0),
                at(0.2, 0.75),
                at(0.0, 0.75),
            ]
        }
        ShapeKind::Star => circle(10, &|step| if step % 2 == 0 { 0.5 } else { 0.2 }),
    };
    let points = turn(points);
    let convex = !matches!(
        kind,
        ShapeKind::BlockArrow | ShapeKind::SpeechBubble | ShapeKind::Star
    );
    if convex {
        painter.add(Shape::convex_polygon(points, fill, line));
        return;
    }
    // Filled as triangles from a point that sees every corner; the outline goes on top.
    let hub = turn(vec![match kind {
        ShapeKind::SpeechBubble => at(0.3, 0.7),
        ShapeKind::BlockArrow => at(0.6, 0.5),
        _ => at(0.5, 0.5),
    }])[0];
    for index in 0..points.len() {
        painter.add(Shape::convex_polygon(
            vec![hub, points[index], points[(index + 1) % points.len()]],
            fill,
            Stroke::NONE,
        ));
    }
    painter.add(Shape::closed_line(points, line));
}

fn paint_head(
    painter: &egui::Painter,
    tip: Pos2,
    direction: Vec2,
    head: ConnectorHead,
    line: Stroke,
) {
    let size = line.width * 3.0 + 6.0;
    let along = direction.normalized() * size;
    let across = along.rot90() * 0.5;
    match head {
        ConnectorHead::None => {}
        ConnectorHead::Arrow => {
            painter.add(Shape::line(
                vec![tip - along + across, tip, tip - along - across],
                line,
            ));
        }
        ConnectorHead::Triangle => {
            painter.add(Shape::convex_polygon(
                vec![tip, tip - along + across, tip - along - across],
                line.color,
                Stroke::NONE,
            ));
        }
        ConnectorHead::Circle => {
            painter.circle_filled(tip, size / 2.5, line.color);
        }
    }
}

impl Editor for Board {
    fn show(&mut self, ui: &mut Ui) {
        self.keys(ui);
        self.page = self.page.min(self.document.get().pages.len() - 1);
        self.board(ui);
    }

    fn save(&mut self) -> Result<Vec<u8>, String> {
        self.finish_editing();
        self.archive.doc = self.document.get().clone();
        self.archive.save().map_err(|error| {
            format!(
                "{}: {error:?}",
                say(
                    "저장할 수 없습니다",
                    "The whiteboard cannot be saved",
                    "保存できません"
                )
            )
        })
    }

    fn mark_saved(&mut self) {
        self.document.mark_saved();
        self.new = false;
    }

    fn command(&mut self, _: &egui::Context, name: &str, value: &Value, bytes: Vec<u8>) {
        self.error = None;
        if name != "zoom" {
            self.finish_editing();
        }
        match name {
            "undo" => self.document.undo(),
            "redo" => self.document.redo(),
            "tool" => {
                if let Some((_, tool)) = TOOLS.iter().find(|(name, _)| value == name) {
                    self.tool = *tool;
                    self.selected.clear();
                }
            }
            "color" => {
                if let Some(chosen) = value.as_str().and_then(color) {
                    self.recolor(chosen);
                }
            }
            "front" => self.reorder(true),
            "back" => self.reorder(false),
            "duplicate" => self.duplicate(),
            "delete" => self.delete(&self.selected.clone()),
            "fit" => self.fitted = false,
            "zoom" => self.view.zoom_middle(value.as_f64().unwrap_or(1.0) as f32),
            "page" => self.show_page(value.as_u64().unwrap_or(0) as usize),
            "add-page" => self.add_page(),
            "image" => {
                let at = pos2(80.0, 80.0);
                self.add_image(bytes, at);
            }
            _ => {}
        }
    }

    fn state(&self) -> Value {
        let current = match self.tool {
            Tool::Pen => self.pen,
            Tool::Highlighter => self.marker,
            _ => self.color,
        };
        json!({
            "zoom": self.view.zoom,
            "anchor": self.anchor.map(crate::rect_json),
            "tool": TOOLS.iter().find(|(_, tool)| *tool == self.tool).map(|(name, _)| name),
            "color": hex(current),
            "page": self.page,
            "pages": self.document.get().pages.iter().map(|page| page.title.clone()).collect::<Vec<_>>(),
            "error": self.error,
        })
    }

    fn is_dirty(&self) -> bool {
        self.new || self.document.is_dirty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(board: &mut Board, at: Pos2, text: &str) -> String {
        board.tool = Tool::Sticky;
        board.create(Rect::from_min_size(at, vec2(100.0, 80.0)));
        board.editing.as_mut().unwrap().text = text.into();
        board.finish_editing();
        board.selected[0].clone()
    }

    #[test]
    fn a_saved_board_opens_with_the_same_objects() {
        let mut board = Board::open(&[]).unwrap();
        let first = note(&mut board, pos2(0.0, 0.0), "가나\n다");
        let second = note(&mut board, pos2(300.0, 0.0), "라");
        board.connect(pos2(50.0, 40.0), pos2(350.0, 40.0));
        board.tool = Tool::Table;
        board.create(Rect::from_min_size(pos2(0.0, 200.0), vec2(300.0, 90.0)));
        board.add_image(PIXEL.to_vec(), pos2(0.0, 400.0));
        assert!(
            board.is_dirty() && board.error.is_none(),
            "{:?}",
            board.error
        );
        let bytes = board.save().unwrap();
        let again = Board::open(&bytes).unwrap();
        assert_eq!(again.document.get(), board.document.get());
        assert_eq!(plain_text(again.hit(pos2(5.0, 5.0)).unwrap()), "가나\n다");
        assert!(again.archive.resources.values().any(|bytes| bytes == PIXEL));

        let connector: ConnectorProps = again
            .document
            .get()
            .objects
            .iter()
            .find(|object| object.kind == ObjectKind::Connector)
            .and_then(props)
            .unwrap();
        assert!(
            matches!(&connector.start, ConnectorEnd::Anchor { object_id, .. } if *object_id == first)
        );
        assert!(
            matches!(&connector.end, ConnectorEnd::Anchor { object_id, .. } if *object_id == second)
        );
        assert_eq!(
            connector_path(again.document.get(), &connector),
            [pos2(100.0, 40.0), pos2(300.0, 40.0)]
        );
    }

    #[test]
    fn deleting_a_note_takes_its_connectors_and_undo_brings_both_back() {
        let mut board = Board::open(&[]).unwrap();
        let first = note(&mut board, pos2(0.0, 0.0), "가");
        note(&mut board, pos2(300.0, 0.0), "나");
        board.connect(pos2(50.0, 40.0), pos2(350.0, 40.0));
        board.delete(&[first]);
        assert_eq!(board.objects().len(), 1);
        board.document.undo();
        assert_eq!(board.objects().len(), 3);
    }

    #[test]
    fn moving_and_resizing_a_pen_stroke_moves_its_points() {
        let mut board = Board::open(&[]).unwrap();
        board.tool = Tool::Pen;
        board.drag = Some((
            Drag::Draw(vec![[0.0, 0.0, 0.5], [100.0, 50.0, 0.5]]),
            board.document.get().clone(),
        ));
        board.end_drag(pos2(100.0, 50.0));
        let mut object = board.objects()[0].clone();
        move_object(&mut object, vec2(10.0, 10.0));
        resize_object(&mut object, pos2(210.0, 60.0));
        assert_eq!(
            stroke_points(&props(&object).unwrap()),
            [pos2(10.0, 10.0), pos2(210.0, 60.0)]
        );
    }

    /// A 1x1 PNG.
    const PIXEL: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
}
