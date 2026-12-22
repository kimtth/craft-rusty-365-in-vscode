//! The Teams service: a separate program, so a problem in it cannot take open documents down.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;

use anyhow::{Context as _, Result};
use tao::event_loop::EventLoopProxy;

use crate::Ask;

pub struct Teams {
    program: PathBuf,
    demo: bool,
    events: EventLoopProxy<Ask>,
    running: Mutex<Option<(Child, ChildStdin)>>,
}

impl Teams {
    pub fn new(program: PathBuf, demo: bool, events: EventLoopProxy<Ask>) -> Self {
        Self {
            program,
            demo,
            events,
            running: Mutex::new(None),
        }
    }

    /// Passes one JSON request on. The service starts with the first one, and again after it ended.
    pub fn send(&self, request: &str) -> Result<()> {
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let ended = running
            .as_mut()
            .is_none_or(|(child, _)| !matches!(child.try_wait(), Ok(None)));
        if ended {
            *running = Some(self.start()?);
        }
        let (_, input) = running
            .as_mut()
            .context("the Teams service did not start")?;
        writeln!(input, "{}", request.replace(['\r', '\n'], " "))
            .context("the Teams service stopped")?;
        Ok(input.flush()?)
    }

    fn start(&self) -> Result<(Child, ChildStdin)> {
        let mut command = Command::new(&self.program);
        if self.demo {
            command.arg("--demo");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("cannot start {}", self.program.display()))?;
        let input = child
            .stdin
            .take()
            .context("no input to the Teams service")?;
        let output = child
            .stdout
            .take()
            .context("no output from the Teams service")?;
        let events = self.events.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if serde_json::from_str::<serde::de::IgnoredAny>(&line).is_ok() {
                    let _ = events.send_event(Ask::Teams(line));
                }
            }
            let _ = events.send_event(Ask::Teams(
                r#"{"event":"connection","data":"offline"}"#.into(),
            ));
        });
        Ok((child, input))
    }
}
