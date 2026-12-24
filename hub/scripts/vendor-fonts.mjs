// Edits the copied Craft apps so they take this computer's fonts from the page, and so that Word leaves out
// the upstream community button. vendor.ps1 runs it after each copy.
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const vendor = join(dirname(dirname(fileURLToPath(import.meta.url))), 'vendor')

/** Replaces exact pieces of a file, and stops when the project changed them. */
function edit(file, pairs) {
  const path = join(vendor, file)
  const original = readFileSync(path, 'utf8')
  const eol = original.includes('\r\n') ? '\r\n' : '\n'
  let text = original.replaceAll('\r\n', '\n')
  for (const [from, to] of pairs) {
    const removes = from.includes(to)
    if (removes ? !text.includes(from) : text.includes(to)) continue
    if (!text.includes(from)) throw new Error(`${file} changed: review the edit "${from.slice(0, 60)}"`)
    text = text.replace(from, () => to)
  }
  text = text.replaceAll('\n', eol)
  if (text !== original) writeFileSync(path, text)
}

/** Reads `window.pageFonts`, a list of `{ name, bytes, scripts }`, and empties it. */
const READER = `/// Fonts of this computer that the page read for the document (\`web/fonts.js\` in Rusty Office).
/// The last part names the scripts that every text may fall back to the font for.
fn page_fonts() -> Vec<(String, Vec<u8>, String)> {
    use web_sys::wasm_bindgen::{JsCast as _, JsValue};
    let Some(window) = web_sys::window() else { return Vec::new() };
    let get = |target: &JsValue, key: &str| js_sys::Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::NULL);
    let Ok(list) = get(&window, "pageFonts").dyn_into::<js_sys::Array>() else { return Vec::new() };
    let _ = js_sys::Reflect::set(&window, &JsValue::from_str("pageFonts"), &JsValue::NULL);
    list.iter()
        .filter_map(|font| {
            let bytes = get(&font, "bytes").dyn_into::<js_sys::Uint8Array>().ok()?.to_vec();
            Some((get(&font, "name").as_string()?, bytes, get(&font, "scripts").as_string().unwrap_or_default()))
        })
        .collect()
}

`

// Word and PowerPoint have a font database that takes files at any time.
edit('wordcraft/apps/wordcraft-web/src/web.rs', [
  ['pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n', 'pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n    for (_, bytes, scripts) in page_fonts() {\n        wordcraft_ui_egui::add_page_face(&bytes, &scripts);\n        wordcraft_fonts::FontDb::global().add_font(bytes);\n    }\n'],
])
edit('deckcraft/apps/deckcraft-web/src/web.rs', [
  ['pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n', 'pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n    for (_, bytes, scripts) in page_fonts() {\n        deckcraft_ui_egui::add_page_face(&bytes, &scripts);\n        deckcraft_fonts::FontDb::global().add_font(bytes);\n    }\n'],
])
edit('deckcraft/apps/deckcraft-web/Cargo.toml', [['deckcraft-engine = { workspace = true }\n', 'deckcraft-engine = { workspace = true }\ndeckcraft-fonts = { workspace = true }\n']])
edit('deckcraft/Cargo.lock', [['name = "deckcraft-web"\nversion = "0.20.0"\ndependencies = [\n "craft",\n "deckcraft-engine",\n', 'name = "deckcraft-web"\nversion = "0.20.0"\ndependencies = [\n "craft",\n "deckcraft-engine",\n "deckcraft-fonts",\n']])

// Excel reads font files by path; in the browser the page's fonts take the place of the folder.
edit('gridcraft/apps/gridcraft-web/src/web.rs', [
  ['pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n', 'pub fn start() {\n    eframe::WebLogger::init(log::LevelFilter::Info).ok();\n    gridcraft_ui_egui::fonts::add_page_fonts(page_fonts());\n'],
])
edit('gridcraft/crates/ui-egui/src/fonts.rs', [
  ['#[cfg(target_arch = "wasm32")]\npub(crate) fn read_font(_path: &std::path::Path) -> Option<Vec<u8>> {\n    None\n}', `/// The fonts the page gave: file name, bytes, and the scripts every text may fall back to it for.
#[cfg(target_arch = "wasm32")]
static PAGE_FONTS: OnceLock<Vec<(String, std::sync::Arc<Vec<u8>>, String)>> = OnceLock::new();

/// Takes the fonts the page read from the computer, in place of a scan. Call it before the app starts.
#[cfg(target_arch = "wasm32")]
pub fn add_page_fonts(files: Vec<(String, Vec<u8>, String)>) {
    let mut faces = Vec::new();
    for (name, bytes, _) in &files {
        for (index, family, names, style) in file_faces(bytes) {
            faces.push(Face { family, names, path: PathBuf::from(name), index, weight: style_weight(&style), italic: style_italic(&style) });
        }
    }
    let _ = CATALOG.set(faces);
    let _ = PAGE_FONTS.set(files.into_iter().map(|(name, bytes, scripts)| (name, std::sync::Arc::new(bytes), scripts)).collect());
}

/// The page's fonts for scripts that the other fonts lack.
#[cfg(target_arch = "wasm32")]
pub(crate) fn page_fallback() -> impl Iterator<Item = (String, std::sync::Arc<Vec<u8>>)> {
    PAGE_FONTS.get().into_iter().flatten().filter(|font| !font.2.is_empty()).map(|font| (font.0.clone(), font.1.clone()))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn read_font(path: &std::path::Path) -> Option<Vec<u8>> {
    let name = path.to_str()?;
    PAGE_FONTS.get()?.iter().find(|font| font.0 == name).map(|font| font.1.to_vec())
}`],
  ['#[cfg(not(target_arch = "wasm32"))]\nconst MAX_FAMILY_NAMES', 'const MAX_FAMILY_NAMES'],
  ['#[cfg(not(target_arch = "wasm32"))]\nfn style_weight', 'fn style_weight'],
  ['#[cfg(not(target_arch = "wasm32"))]\nfn style_italic', 'fn style_italic'],
  ['#[cfg(not(target_arch = "wasm32"))]\nfn file_faces', 'fn file_faces'],
])
edit('gridcraft/crates/ui-egui/src/theme/font_fallback.rs', [
  ['#[cfg(not(target_arch = "wasm32"))]\nuse super::Arc;', 'use super::Arc;'],
  ['pub(super) fn load_fallback(_fonts: &mut FontDefinitions, _han: HanOrder) -> Vec<String> {\n    Vec::new()\n}', `pub(super) fn load_fallback(fonts: &mut FontDefinitions, _han: HanOrder) -> Vec<String> {
    crate::fonts::page_fallback()
        .map(|(name, bytes)| {
            let key = format!("sys-cjk-{name}");
            let mut face = egui::FontData::from_blob(bytes, 0);
            face.tweak.set_baseline_fallback(true);
            fonts.font_data.insert(key.clone(), Arc::new(face));
            key
        })
        .collect()
}`],
])

// Word's title bar otherwise invites Rusty Office users to the upstream project's chat server.
edit('wordcraft/crates/ui-egui/src/prefs.rs', [['            show_discord: true,\n', '            show_discord: false,\n']])

// PDF looks for Windows font files when a document does not carry its own.
edit('pdfcraft/apps/pdfcraft-web/Cargo.toml', [['pdfcraft-ui-egui = { workspace = true', 'pdfcraft-render = { workspace = true }\npdfcraft-ui-egui = { workspace = true']])
edit('pdfcraft/Cargo.lock', [[' "js-sys",\n "pdfcraft-ui-egui",\n "serde_json",\n "wasm-bindgen-futures",\n "web-sys",\n]\n', ' "js-sys",\n "pdfcraft-render",\n "pdfcraft-ui-egui",\n "serde_json",\n "wasm-bindgen-futures",\n "web-sys",\n]\n']])
edit('pdfcraft/crates/render/src/lib.rs', [['mod system_font;', 'mod system_font;\npub use system_font::add_page_fonts;']])
edit('pdfcraft/apps/pdfcraft-web/src/main.rs', [
  ['    use pdfcraft_ui_egui::{AppServices, PdfCraftApp};\n', '    use pdfcraft_ui_egui::{AppServices, PdfCraftApp};\n\n    let fonts = page_fonts();\n    for (_, bytes, scripts) in &fonts {\n        pdfcraft_ui_egui::add_page_face(bytes, scripts);\n    }\n    pdfcraft_render::add_page_fonts(fonts.into_iter().map(|(name, bytes, _)| (name, bytes)));\n'],
])
edit('pdfcraft/crates/render/src/system_font.rs', [
  ['if cfg!(target_arch = "wasm32") || std::env::var_os', 'if std::env::var_os'],
  ['let files: Vec<PathBuf> = if cfg!(windows) {', 'let files: Vec<PathBuf> = if cfg!(any(windows, target_arch = "wasm32")) {'],
  ['fn read_file(path: &Path, max: u64) -> Option<Vec<u8>> {\n', `/// The fonts the page read from this computer, by lowercase file name.
static PAGE_FONTS: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

/// Adds fonts for a browser, which has no font folder.
pub fn add_page_fonts(fonts: impl IntoIterator<Item = (String, Vec<u8>)>) {
    let mut held = PAGE_FONTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    held.extend(fonts.into_iter().map(|(name, bytes)| (name.to_lowercase(), bytes)));
}

fn read_file(path: &Path, max: u64) -> Option<Vec<u8>> {
    if cfg!(target_arch = "wasm32") {
        // A Windows path is one plain name to the browser's path rules.
        let name = path.to_str()?.rsplit(['/', '\\\\']).next()?.to_lowercase();
        let held = PAGE_FONTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        return held.iter().find(|font| font.0 == name).map(|font| font.1.clone());
    }
`],
])

/** The menus of Word, PowerPoint and PDF share one font stack. Its fonts have to live as long as the app. */
const MENU_FACES = `
/// Fonts of this computer for the menus, in the scripts that the embedded ones lack.
static PAGE_FACES: std::sync::Mutex<Vec<craft::ui::fonts::EmbeddedFace>> = std::sync::Mutex::new(Vec::new());

/// Adds a font for \`scripts\`, such as \`Jpan Hang\`, to the menus. Call it before the app starts.
pub fn add_page_face(bytes: &[u8], scripts: &str) {
    if scripts.is_empty() {
        return;
    }
    let tags: Vec<&'static str> = [("Jpan", "Jpan"), ("Hang", "Hang"), ("Hang", "Kore"), ("Hans", "Hans"), ("Hans", "Hant")]
        .into_iter()
        .filter(|(script, _)| scripts.contains(script))
        .map(|(_, tag)| tag)
        .collect();
    let mut faces = PAGE_FACES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let family: &'static str = Box::leak(format!("Page {scripts}").into_boxed_str());
    faces.push(craft::ui::fonts::EmbeddedFace {
        family,
        style: "Regular",
        scripts: Vec::leak(tags),
        index: 0,
        bytes: Vec::leak(bytes.to_vec()),
        role: None,
    });
}

/// The fonts that [\`add_page_face\`] added.
pub(crate) fn page_faces() -> Vec<craft::ui::fonts::EmbeddedFace> {
    PAGE_FACES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}
`
for (const [file, from, to, module] of [
  ['wordcraft/crates/ui-egui/src/app/fonts.rs', '.craft_faces(faces).languages(', '.craft_faces(faces).craft_faces(&crate::page_faces()).languages('],
  ['deckcraft/crates/ui-egui/src/app.rs', '        .craft_faces(&faces)\n', '        .craft_faces(&faces)\n        .craft_faces(&crate::page_faces())\n'],
  ['pdfcraft/crates/ui-egui/src/fonts.rs', '        .craft_faces(pdfcraft_fonts::CRAFT_FONTS)\n', '        .craft_faces(pdfcraft_fonts::CRAFT_FONTS)\n        .craft_faces(&crate::page_faces())\n'],
]) edit(file, [[from, to]])
for (const app of ['wordcraft', 'deckcraft', 'pdfcraft']) {
  const file = `${app}/crates/ui-egui/src/lib.rs`
  const path = join(vendor, file)
  const text = readFileSync(path, 'utf8')
  if (!text.includes('fn add_page_face')) writeFileSync(path, text.trimEnd() + '\n' + MENU_FACES)
}

for (const [file, before] of [
  ['wordcraft/apps/wordcraft-web/src/web.rs', 'pub fn start() {'],
  ['deckcraft/apps/deckcraft-web/src/web.rs', '/// Start the browser shell'],
  ['gridcraft/apps/gridcraft-web/src/web.rs', '/// Starts the eframe web runner'],
]) edit(file, [[before, READER + before]])
edit('pdfcraft/apps/pdfcraft-web/src/main.rs', [['#[cfg(target_arch = "wasm32")]\nfn main() {', READER.replace('fn page_fonts', '#[cfg(target_arch = "wasm32")]\nfn page_fonts') + '#[cfg(target_arch = "wasm32")]\nfn main() {']])
