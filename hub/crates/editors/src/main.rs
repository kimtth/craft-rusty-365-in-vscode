//! Runs the editors on the page's canvas. The page sends `hubedit:open` and `hubedit:save-now`
//! as events on the canvas and hears `hubedit:ready`, `save`, `dirty`, `preview` and `failed`,
//! the same messages the Craft apps use. `hubedit:command` and `hubedit:state` join the page's tools
//! to the document.

#[cfg(target_arch = "wasm32")]
mod web {
    use std::sync::Arc;

    use eframe::egui;
    use hub_editors::app::{App, Inbox, Incoming, Outgoing};
    use js_sys::{Object, Reflect, Uint8Array};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast as _, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{CustomEvent, CustomEventInit, HtmlCanvasElement};

    const CANVAS_ID: &str = "hubedit_canvas";

    struct Page(App);

    impl eframe::App for Page {
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            self.0.show(ui);
        }
    }

    fn post(canvas: &HtmlCanvasElement, kind: &str, fields: &[(&str, JsValue)]) {
        let detail = Object::new();
        for (key, value) in fields {
            let _ = Reflect::set(&detail, &(*key).into(), value);
        }
        let init = CustomEventInit::new();
        init.set_detail(&detail);
        if let Ok(event) = CustomEvent::new_with_event_init_dict(&format!("hubedit:{kind}"), &init)
        {
            let _ = canvas.dispatch_event(&event);
        }
    }

    fn send(canvas: &HtmlCanvasElement, message: Outgoing) {
        match message {
            Outgoing::Save { name, bytes } => {
                let bytes = Uint8Array::from(bytes.as_slice()).buffer();
                post(
                    canvas,
                    "save",
                    &[
                        ("name", name.into()),
                        ("bytes", bytes.into()),
                        ("saveAs", false.into()),
                    ],
                );
            }
            Outgoing::Dirty(dirty) => post(canvas, "dirty", &[("dirty", dirty.into())]),
            Outgoing::Preview(html) => post(
                canvas,
                "preview",
                &[("html", html.map_or(JsValue::NULL, JsValue::from))],
            ),
            Outgoing::State(state) => post(canvas, "state", &[("state", state.into())]),
            Outgoing::Failed(error) => post(canvas, "failed", &[("error", error.into())]),
        }
    }

    fn listen(canvas: &HtmlCanvasElement, kind: &str, handler: impl Fn(CustomEvent) + 'static) {
        let handler = Closure::<dyn Fn(CustomEvent)>::new(handler);
        let _ = canvas.add_event_listener_with_callback(
            &format!("hubedit:{kind}"),
            handler.as_ref().unchecked_ref(),
        );
        handler.forget();
    }

    fn bytes_of(event: &CustomEvent) -> Vec<u8> {
        let value = Reflect::get(&event.detail(), &"bytes".into()).unwrap_or(JsValue::NULL);
        if value.is_instance_of::<Uint8Array>() || value.is_instance_of::<js_sys::ArrayBuffer>() {
            Uint8Array::new(&value).to_vec()
        } else {
            Vec::new()
        }
    }

    fn text_of(event: &CustomEvent, key: &str) -> Option<String> {
        Reflect::get(&event.detail(), &key.into()).ok()?.as_string()
    }

    async fn fetch(url: &str) -> Option<Vec<u8>> {
        let response = JsFuture::from(web_sys::window()?.fetch_with_str(url))
            .await
            .ok()?;
        let response: web_sys::Response = response.dyn_into().ok()?;
        if !response.ok() {
            return None;
        }
        Some(Uint8Array::new(&JsFuture::from(response.array_buffer().ok()?).await.ok()?).to_vec())
    }

    /// The page offers Korean and Japanese fonts; the fonts built into egui have neither.
    async fn fonts(canvas: &HtmlCanvasElement) -> egui::FontDefinitions {
        let mut fonts = egui::FontDefinitions::default();
        let mut families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
            .map(|family| fonts.families[&family].clone());
        let mut bold = families[0].clone();
        for (attribute, name) in [
            ("data-font", "hangul"),
            ("data-font-bold", "hangul-bold"),
            ("data-font-kana", "kana"),
        ] {
            let Some(url) = canvas.get_attribute(attribute) else {
                continue;
            };
            let Some(bytes) = fetch(&url).await else {
                continue;
            };
            fonts
                .font_data
                .insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
            match name {
                "hangul" => families[0].insert(0, name.into()),
                "hangul-bold" => bold.insert(0, name.into()),
                _ => families[0].insert(1, name.into()),
            }
            if name != "hangul-bold" {
                // Beside the code font, these letters sit too high.
                let code = format!("{name}-code");
                let tweak = egui::FontTweak {
                    y_offset_factor: 0.12,
                    ..Default::default()
                };
                let data = egui::FontData::clone(&fonts.font_data[name]).tweak(tweak);
                fonts.font_data.insert(code.clone(), Arc::new(data));
                families[1].push(code);
                bold.push(name.into());
            }
        }
        let [text, code] = families;
        fonts.families.insert(egui::FontFamily::Proportional, text);
        fonts.families.insert(egui::FontFamily::Monospace, code);
        fonts
            .families
            .insert(egui::FontFamily::Name("bold".into()), bold);
        fonts
    }

    pub fn start() {
        wasm_bindgen_futures::spawn_local(async {
            let canvas = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id(CANVAS_ID))
                .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok());
            let Some(canvas) = canvas else { return };
            hub_editors::set_language(&canvas.get_attribute("data-lang").unwrap_or_default());
            let fonts = fonts(&canvas).await;
            let page = canvas.clone();
            let started = eframe::WebRunner::new()
                .start(
                    canvas.clone(),
                    eframe::WebOptions::default(),
                    Box::new(move |context| {
                        context.egui_ctx.set_fonts(fonts);
                        let inbox = Inbox::default();
                        let (opened, ctx) = (inbox.clone(), context.egui_ctx.clone());
                        listen(&page, "open", move |event| {
                            opened.borrow_mut().push_back(Incoming::Open {
                                name: text_of(&event, "name").unwrap_or_default(),
                                bytes: bytes_of(&event),
                            });
                            ctx.request_repaint();
                        });
                        let (asked, ctx) = (inbox.clone(), context.egui_ctx.clone());
                        listen(&page, "save-now", move |_| {
                            asked.borrow_mut().push_back(Incoming::Save);
                            ctx.request_repaint();
                        });
                        let (told, ctx) = (inbox.clone(), context.egui_ctx.clone());
                        listen(&page, "command", move |event| {
                            let value = text_of(&event, "value")
                                .and_then(|value| serde_json::from_str(&value).ok())
                                .unwrap_or_default();
                            told.borrow_mut().push_back(Incoming::Command {
                                name: text_of(&event, "id").unwrap_or_default(),
                                value,
                                bytes: bytes_of(&event),
                            });
                            ctx.request_repaint();
                        });
                        let target = page.clone();
                        Ok(Box::new(Page(App::new(
                            &context.egui_ctx,
                            inbox,
                            Box::new(move |message| send(&target, message)),
                        ))))
                    }),
                )
                .await;
            match started {
                Ok(()) => post(&canvas, "ready", &[]),
                Err(error) => post(&canvas, "failed", &[("error", error)]),
            }
        });
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    web::start();
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("hub-editors-web runs in a browser: build it for wasm32-unknown-unknown");
}
