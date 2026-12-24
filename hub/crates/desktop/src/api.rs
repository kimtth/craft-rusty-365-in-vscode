//! The page's requests: its own files under `/`, and actions under `/api/`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use anyhow::{Context as _, Result, bail};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use wry::http::{Method, Request, Response, StatusCode, header};

use crate::Ask;
use crate::teams::Teams;

pub struct Api {
    /// The folder with the web page.
    pub web: PathBuf,
    /// The folder for the app's own files.
    pub data: PathBuf,
    /// Files named on the command line.
    pub files: Vec<PathBuf>,
    pub teams: Teams,
    pub events: EventLoopProxy<Ask>,
    pub started: Arc<AtomicBool>,
}

type Answer = Response<Cow<'static, [u8]>>;

fn answer(status: StatusCode, content_type: &str, body: Vec<u8>) -> Answer {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Cow::Owned(body))
        .unwrap_or_default()
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "xml" => "text/xml; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "ttf" => "font/ttf",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Files that Office or a PDF reader opens when Rusty Office cannot.
const OFFICE: [&str; 13] = ["docx", "dotx", "doc", "odt", "rtf", "xlsx", "xltx", "xls", "ods", "pptx", "potx", "ppsx", "pdf"];

fn decode(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// When the file last changed, as text the page keeps and sends back with a save.
fn modified(path: &Path) -> Result<String> {
    Ok(fs::metadata(path)?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_nanos()
        .to_string())
}

/// Size, and the last change in milliseconds since 1970, for the file lists.
fn facts(path: &Path) -> Result<(u64, u64)> {
    let metadata = fs::metadata(path)?;
    let changed = metadata.modified()?.duration_since(UNIX_EPOCH)?.as_millis();
    Ok((metadata.len(), u64::try_from(changed)?))
}

/// Writes beside the file first, so a failed save leaves the old file whole.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .context("the path has no file name")?
        .to_string_lossy();
    let draft = path.with_file_name(format!("~{name}.{}.tmp", std::process::id()));
    let written = fs::write(&draft, bytes).and_then(|()| fs::rename(&draft, path));
    if written.is_err() {
        let _ = fs::remove_file(&draft);
    }
    written.with_context(|| format!("cannot write {}", path.display()))
}

/// Folders first, then names without regard to case. Hidden files stay out.
fn list(path: &Path) -> Result<Value> {
    let mut entries: Vec<(bool, String, PathBuf)> = fs::read_dir(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .filter_map(Result::ok)
        .map(|entry| {
            (
                entry.path().is_dir(),
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .filter(|(_, name, _)| !name.starts_with(['.', '~']) && name != "node_modules")
        .collect();
    entries.sort_by_key(|(folder, name, _)| (!folder, name.to_lowercase()));
    Ok(entries.into_iter().map(|(folder, name, path)| {
        let (size, modified) = facts(&path).unwrap_or_default();
        json!({ "folder": folder, "name": name, "path": path, "size": size, "modified": modified })
    }).collect())
}

/// A free name in `folder`: `report.docx`, then `report (1).docx`.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let name = Path::new(name).file_name().map_or_else(
        || "download".into(),
        |name| name.to_string_lossy().into_owned(),
    );
    let name: String = name
        .chars()
        .map(|letter| {
            if r#"<>:"/\|?*"#.contains(letter) || letter.is_control() {
                '_'
            } else {
                letter
            }
        })
        .collect();
    let (stem, extension) = name
        .rsplit_once('.')
        .map_or((name.as_str(), String::new()), |(stem, extension)| {
            (stem, format!(".{extension}"))
        });
    std::iter::once(folder.join(&name))
        .chain((1..).map(|number| folder.join(format!("{stem} ({number}){extension}"))))
        .find(|path| !path.exists())
        .unwrap_or_else(|| folder.join(&name))
}

impl Api {
    pub fn answer(&self, request: Request<Vec<u8>>) -> Answer {
        let path = decode(request.uri().path());
        let Some(name) = path.strip_prefix("/api/") else {
            return self.page(path.trim_start_matches('/'));
        };
        let query: HashMap<String, String> = request
            .uri()
            .query()
            .unwrap_or_default()
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (decode(key), decode(value)))
            .collect();
        // Only a POST may change something: a picture address in a previewed page is always a GET.
        let reads = matches!(name, "read" | "list");
        if !reads && request.method() != Method::POST {
            return answer(StatusCode::METHOD_NOT_ALLOWED, "text/plain", Vec::new());
        }
        self.act(name, &query, request.body())
            .unwrap_or_else(|error| {
                answer(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "text/plain; charset=utf-8",
                    format!("{error:#}").into_bytes(),
                )
            })
    }

    fn page(&self, name: &str) -> Answer {
        if name == "system-fonts" {
            return answer(
                StatusCode::OK,
                "application/json",
                json!(crate::fonts::list()).to_string().into_bytes(),
            );
        }
        if let Some(font) = name.strip_prefix("system-fonts/") {
            return match crate::fonts::read(font) {
                Some(bytes) => answer(StatusCode::OK, "application/octet-stream", bytes),
                None => answer(StatusCode::NOT_FOUND, "text/plain", b"not found".to_vec()),
            };
        }
        let inside = Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        match fs::read(self.web.join(name)) {
            Ok(bytes) if inside => answer(StatusCode::OK, content_type(Path::new(name)), bytes),
            _ => answer(StatusCode::NOT_FOUND, "text/plain", b"not found".to_vec()),
        }
    }

    fn downloads(&self) -> Result<PathBuf> {
        let folder = self.data.join("downloads");
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    fn act(&self, name: &str, query: &HashMap<String, String>, body: &[u8]) -> Result<Answer> {
        let value = |key: &str| {
            query
                .get(key)
                .map(String::as_str)
                .with_context(|| format!("missing {key}"))
        };
        let chosen = |path: Option<PathBuf>| json!(path);
        let result = match name {
            "start" => {
                self.started.store(true, Ordering::Relaxed);
                json!({ "files": self.files, "downloads": self.downloads()? })
            }
            "list" => list(Path::new(value("path")?))?,
            "stat" => {
                let paths: Vec<PathBuf> = serde_json::from_slice(body)?;
                paths
                    .iter()
                    .map(|path| {
                        facts(path).map_or(
                            Value::Null,
                            |(size, modified)| json!({ "size": size, "modified": modified }),
                        )
                    })
                    .collect()
            }
            "reveal" => {
                // Explorer wants the comma and the path in one piece, so the path is quoted by hand.
                let argument = format!(
                    "/select,\"{}\"",
                    value("path")?.replace('/', "\\").replace('"', "")
                );
                std::process::Command::new("explorer.exe")
                    .raw_arg(argument)
                    .spawn()?;
                Value::Null
            }
            // The program that Windows opens this kind of file with. Only documents: this must never start a program.
            "open-outside" => {
                let path = Path::new(value("path")?);
                let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                if !OFFICE.contains(&extension.as_str()) || !path.is_file() {
                    bail!("this file cannot be opened: {}", path.display());
                }
                open::that_detached(path)?;
                Value::Null
            }
            "read" => {
                let path = Path::new(value("path")?);
                let bytes =
                    fs::read(path).with_context(|| format!("cannot open {}", path.display()))?;
                let mut file = answer(StatusCode::OK, "application/octet-stream", bytes);
                file.headers_mut()
                    .insert("x-modified", modified(path)?.parse()?);
                return Ok(file);
            }
            "write" => {
                let path = Path::new(value("path")?);
                if let Some(expected) = query.get("modified")
                    && modified(path).is_ok_and(|now| now != *expected)
                {
                    return Ok(answer(StatusCode::CONFLICT, "text/plain", Vec::new()));
                }
                write_whole(path, body)?;
                return Ok(answer(
                    StatusCode::OK,
                    "text/plain",
                    modified(path)?.into_bytes(),
                ));
            }
            "new" => {
                let path = Path::new(value("path")?);
                let extension = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                // Formats without a blank file start from empty bytes; their editors fill them.
                write_whole(
                    path,
                    &fs::read(self.web.join(format!("blank/blank.{extension}")))
                        .unwrap_or_default(),
                )?;
                json!(path)
            }
            "pick-folder" => chosen(rfd::FileDialog::new().pick_folder()),
            "pick-file" => {
                let extensions: Vec<&str> = query
                    .get("extensions")
                    .map(|list| list.split(',').collect())
                    .unwrap_or_default();
                chosen(
                    rfd::FileDialog::new()
                        .add_filter("Rusty Office", &extensions)
                        .pick_file(),
                )
            }
            "pick-save" => chosen(save_dialog(value("name")?).save_file()),
            "download" => {
                let path = free_path(&self.downloads()?, value("name")?);
                write_whole(&path, body)?;
                json!(path)
            }
            "teams" => {
                self.teams.send(std::str::from_utf8(body)?)?;
                Value::Null
            }
            "open-url" => {
                let url = value("url")?;
                if !["https://", "http://", "mailto:"]
                    .iter()
                    .any(|scheme| url.starts_with(scheme))
                {
                    bail!("this address cannot be opened: {url}");
                }
                open::that_detached(url)?;
                Value::Null
            }
            "quit" => {
                let _ = self.events.send_event(Ask::Quit);
                Value::Null
            }
            _ => return Ok(answer(StatusCode::NOT_FOUND, "text/plain", Vec::new())),
        };
        Ok(answer(
            StatusCode::OK,
            "application/json",
            result.to_string().into_bytes(),
        ))
    }
}

fn save_dialog(name: &str) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().set_file_name(name);
    match name.rsplit_once('.') {
        Some((_, extension)) => dialog.add_filter(extension.to_uppercase(), &[extension]),
        None => dialog,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("rusty-office-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_save_replaces_the_file_and_leaves_nothing_else() {
        let folder = folder("write");
        let path = folder.join("보고서.docx");
        write_whole(&path, b"old").unwrap();
        write_whole(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(list(&folder).unwrap().as_array().unwrap().len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn downloads_never_replace_a_file_or_leave_the_folder() {
        let folder = folder("download");
        fs::write(folder.join("a.pdf"), b"").unwrap();
        assert_eq!(free_path(&folder, "a.pdf"), folder.join("a (1).pdf"));
        assert_eq!(free_path(&folder, "../../b:c.pdf"), folder.join("b_c.pdf"));
        fs::remove_dir_all(folder).unwrap();
    }
}
