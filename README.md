# CraftHub

Edit documents and chat in Teams in one window. CraftHub runs as a Windows app and as a VS Code extension.

> **Early version.** You build it from source; there is no installer yet. Teams has been tested with sample data only.

## What it does

| Area | Details |
|---|---|
| Office files | Word, Excel, PowerPoint, PDF |
| Other documents | Markdown, HTML, Hangul (`.hwp`, `.hwpx`) |
| Drawings | Mind maps (`.xmind`), diagrams (`.drawio`), whiteboards (`.whiteboard`) |
| Teams | Chats, channels and calendar. No calls or meetings |
| Window | Tabs, two documents side by side, chat beside a document, one search for files, chats and commands (`Ctrl+K`) |
| Languages | Korean, English, Japanese |

## How it works

Both apps show the same web page. The page puts each file in the editor for its format. Most editors are Rust code compiled to WebAssembly, which is a fast program format for browsers.

```text
Windows app (Rust) ──┐                 ┌─ Craft engines: Word, Excel, PowerPoint, PDF
                     ├── web page ─────┼─ hub/crates/editors: Markdown, HTML, mind map, whiteboard
VS Code extension ───┘                 ├─ rhwp: Hangul
        │                              └─ draw.io: diagrams
        └── crafthub-teams: a separate program that talks to Teams
```

Documents stay on your computer. Text uses the fonts installed in Windows, and Noto Sans CJK when one is missing.

## Build and run

You need 64-bit Windows, [Rust](https://rustup.rs) 1.95 or newer, [Node.js](https://nodejs.org) 22.12 or newer, PowerShell 7, and Visual Studio with the "Desktop development with C++" workload. The first build can take an hour.

```powershell
rustup target add wasm32-unknown-unknown
cd hub
npm ci
. .\scripts\msvc.ps1      # finds the C++ tools
npm run build:web         # editors and pages, into dist\web
cargo build               # the app and the Teams program
```

**Windows app**, with sample Teams data:

```powershell
$env:CRAFTHUB_WEB = "$pwd\dist\web"
.\target\debug\crafthub.exe --demo
```

Leave out `--demo` to sign in to your own Teams account.

**VS Code extension**:

```powershell
New-Item -ItemType Junction vscode\web -Target "$pwd\dist\web"
New-Item -ItemType Directory vscode\bin
Copy-Item target\debug\crafthub-teams.exe vscode\bin
code --extensionDevelopmentPath="$pwd\vscode"
```

Set `crafthub.teams.demo` to `true` for sample Teams data.

## Folders

| Folder | Contents |
|---|---|
| `hub/web` | The window, the editor page and the Teams page |
| `hub/crates` | The Windows app, our own editors and the Teams program |
| `hub/vscode` | The VS Code extension |
| `hub/vendor` | Copies of the projects that CraftHub builds on |
| `hub/scripts` | Build scripts |

## Limits

- The Teams part uses the services behind the Teams web app, not a public Microsoft API. They can change, and your organisation may not allow it.
- Password-protected Hangul files open, but cannot be saved.
- Text recognition (OCR) in PDF files is not included.

## Licence

[NOTICE.md](NOTICE.md) lists the projects CraftHub builds on. CraftHub is not affiliated with Microsoft.
