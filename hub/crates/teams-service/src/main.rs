//! Reads one JSON request per line from stdin and writes responses and events to stdout.
//! The app that starts this program owns it: when stdin closes, the program ends.

use std::io::{BufRead, Write};

use serde_json::{Value, json};
use teams_service::{Outbox, Service};

fn main() -> anyhow::Result<()> {
    let demo = std::env::args().any(|argument| argument == "--demo");
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<Value>();
    std::thread::spawn(move || {
        let mut out = std::io::stdout().lock();
        while let Some(message) = receiver.blocking_recv() {
            if writeln!(out, "{message}").and_then(|()| out.flush()).is_err() {
                return;
            }
        }
    });
    let outbox = Outbox::new(sender);
    let service = {
        let _guard = runtime.enter();
        if demo { Service::demo(outbox.clone())? } else { Service::live(outbox.clone())? }
    };

    for line in std::io::stdin().lock().lines() {
        let Ok(request) = serde_json::from_str::<Value>(&line?) else { continue };
        let (service, outbox) = (service.clone(), outbox.clone());
        runtime.spawn(async move {
            let id = request["id"].clone();
            let method = request["method"].as_str().unwrap_or_default().to_owned();
            let answer = match service.call(&method, &request["params"]).await {
                Ok(result) => json!({ "id": id, "result": result }),
                Err(error) => json!({ "id": id, "error": format!("{error:#}") }),
            };
            outbox.send(answer);
        });
    }
    runtime.shutdown_background();
    Ok(())
}
