//! The Rusty Office desktop window. The web page in it draws everything; this program gives the page
//! files, dialogs and Teams, over requests to `hub://localhost/api/`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod fonts;
mod teams;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{IconExtWindows as _, WindowBuilderExtWindows as _};
use tao::window::{Icon, ResizeDirection, Window, WindowBuilder};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewExtWindows as _};

use crate::api::Api;
use crate::teams::Teams;

/// What the other threads ask of the window.
pub enum Ask {
    /// One JSON message from the Teams service, for the page.
    Teams(String),
    /// A button or an edge of the window frame, which the page draws.
    Frame(String),
    Quit,
}

/// The page's address: WebView2 shows a custom protocol as `http://<name>.localhost`.
const ORIGIN: &str = "http://hub.localhost/";

fn data_folder() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(base).join("Rusty Office"))
}

/// What the page asks of the window frame.
fn frame(window: &Window, webview: &WebView, ask: &str) {
    let edge = match ask {
        "minimize" => return window.set_minimized(true),
        "maximize" => return window.set_maximized(!window.is_maximized()),
        "drag" => return drop(window.drag_window()),
        "theme:light" => return theme(window, webview, Some(tao::window::Theme::Light)),
        "theme:dark" => return theme(window, webview, Some(tao::window::Theme::Dark)),
        "theme:auto" => return theme(window, webview, None),
        "resize-n" => ResizeDirection::North,
        "resize-s" => ResizeDirection::South,
        "resize-w" => ResizeDirection::West,
        "resize-e" => ResizeDirection::East,
        "resize-nw" => ResizeDirection::NorthWest,
        "resize-ne" => ResizeDirection::NorthEast,
        "resize-sw" => ResizeDirection::SouthWest,
        "resize-se" => ResizeDirection::SouthEast,
        _ => return,
    };
    let _ = window.drag_resize_window(edge);
}

/// The editors follow the colour scheme of the web view; `None` is the Windows setting.
fn theme(window: &Window, webview: &WebView, theme: Option<tao::window::Theme>) {
    window.set_theme(theme);
    let _ = webview.set_theme(match theme {
        Some(tao::window::Theme::Light) => wry::Theme::Light,
        Some(tao::window::Theme::Dark) => wry::Theme::Dark,
        _ => wry::Theme::Auto,
    });
}

fn main() -> Result<()> {
    let program = std::env::current_exe()?;
    let folder = program.parent().context("the program has no folder")?;
    let web = std::env::var_os("RUSTY_OFFICE_WEB").map_or_else(|| folder.join("web"), PathBuf::from);
    let (options, files): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let files = files
        .into_iter()
        .filter_map(|file| std::path::absolute(file).ok())
        .collect();
    let data = data_folder()?;

    let events = EventLoopBuilder::<Ask>::with_user_event().build();
    // Number 1 is the icon that build.rs puts into the program.
    let icon = Icon::from_resource(1, None).ok();
    let window = WindowBuilder::new()
        .with_title("Rusty Office")
        .with_window_icon(icon.clone())
        .with_taskbar_icon(icon)
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(640.0, 480.0))
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .build(&events)?;
    let demo = options.iter().any(|option| option == "--demo");
    let teams = Teams::new(
        folder.join("rusty-office-teams.exe"),
        demo,
        events.create_proxy(),
    );
    let started = Arc::new(AtomicBool::new(false));
    let api = Arc::new(Api {
        web,
        data: data.clone(),
        files,
        teams,
        events: events.create_proxy(),
        started: started.clone(),
    });

    let asks = events.create_proxy();
    let mut context = WebContext::new(Some(data.join("window")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_asynchronous_custom_protocol("hub".into(), move |_, request, responder| {
            let api = api.clone();
            // Dialogs and large files would hold up the window on its own thread.
            std::thread::spawn(move || responder.respond(api.answer(request)));
        })
        .with_ipc_handler(move |request| {
            let _ = asks.send_event(Ask::Frame(request.into_body()));
        })
        .with_navigation_handler(|url| url.starts_with(ORIGIN) || url.starts_with("about:"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_devtools(cfg!(debug_assertions))
        .with_url("hub://localhost/shell.html")
        .build(&window)?;

    let mut maximized = false;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        // The page asks about unsaved files and then calls `quit`.
        let close = |flow: &mut ControlFlow| {
            if !started.load(Ordering::Relaxed) || webview.evaluate_script("hub.closing()").is_err()
            {
                *flow = ControlFlow::Exit;
            }
        };
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => close(flow),
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } if window.is_maximized() != maximized => {
                maximized = window.is_maximized();
                let _ = webview.evaluate_script(&format!("hub.maximized({maximized})"));
            }
            Event::UserEvent(Ask::Frame(ask)) if ask == "close" => close(flow),
            Event::UserEvent(Ask::Frame(ask)) => frame(&window, &webview, &ask),
            Event::UserEvent(Ask::Teams(message)) => {
                let _ = webview.evaluate_script(&format!("hub.teams({message})"));
            }
            Event::UserEvent(Ask::Quit) => *flow = ControlFlow::Exit,
            _ => {}
        }
    })
}
