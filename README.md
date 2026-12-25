# <img src="hub/web/icons/rusty-office.svg" width="40" alt=""> Rusty Office

Built with Rust. Edit documents and chat in Microsoft Teams, all in one window.
Rusty Office is available as both a native Windows app and a VS Code extension. The VS Code extension does not include Teams integration.

Rusty Office is a wrapper around the ArtCraft document editors ([WordCraft](https://github.com/storytold/wordcraft), [GridCraft](https://github.com/storytold/gridcraft), [DeckCraft](https://github.com/storytold/deckcraft), and [PdfCraft](https://github.com/storytold/pdfcraft)), [rhwp](https://github.com/edwardkim/rhwp), and components from [rusty-teams](https://github.com/danieldaeschle/rusty-teams) and [IeumOffice](https://github.com/pblsketch/ieumoffice).

> **Early version.** [Install the VS Code extension from the Marketplace](https://marketplace.visualstudio.com/items?itemName=rusty-office.rusty-office), or build the Windows app from source.

All videos use sample data and are sped up.

<table>
<tr>
<td width="50%">

https://github.com/user-attachments/assets/331223a0-0d3f-46ab-9fae-a64ab9490d39

</td>
<td width="50%">

https://github.com/user-attachments/assets/6b4c7965-137c-4686-8e22-f45b7caac587

</td>
</tr>
<tr>
<td align="center">Windows app</td>
<td align="center">VS Code extension</td>
</tr>
</table>

## How it works

Both apps show the same web page. The page puts each file in the editor for its format. Most editors are Rust code compiled to WebAssembly, which is a fast program format for browsers.

<img src="docs/architecture.webp" width="800" alt="The Windows app and the VS Code extension show one web page. The page opens each file in an editor: Craft engines, hub/crates/editors, rhwp or draw.io. Only the Windows app starts rusty-office-teams, which talks to Teams.">

Documents stay on your computer. Text uses the fonts installed in Windows, and Noto Sans CJK when one is missing.

## What it does

| Area | Details |
|---|---|
| Office files | Word, Excel, PowerPoint, PDF |
| Other documents | Markdown, HTML, Hangul (`.hwp`, `.hwpx`) |
| Drawings | Mind maps (`.xmind`), diagrams (`.drawio`), whiteboards (`.whiteboard`) |
| Teams (Windows app only) | Activity, chats, channels and calendar. Switch between your organizations. No calls or meetings |
| App window | Tabs, two documents side by side, chat beside a document, icon-only left menu, one search for files, chats and commands (`Ctrl+K`) |
| Languages | Korean, English, Japanese |

## Screenshots

All screenshots use sample data.

<table>
  <tr>
    <td width="25%"><img src="docs/screenshots/word.webp" alt="Word document"></td>
    <td width="25%"><img src="docs/screenshots/sheet.webp" alt="Sheet"></td>
    <td width="25%"><img src="docs/screenshots/slides.webp" alt="Slides"></td>
    <td width="25%"><img src="docs/screenshots/pdf.webp" alt="PDF"></td>
  </tr>
  <tr>
    <td align="center">Word</td>
    <td align="center">Sheet</td>
    <td align="center">Slides</td>
    <td align="center">PDF</td>
  </tr>
  <tr>
    <td width="25%"><img src="docs/screenshots/hwp.webp" alt="HWP document"></td>
    <td width="25%"><img src="docs/screenshots/diagram.webp" alt="Diagram"></td>
    <td width="25%"><img src="docs/screenshots/mindmap.webp" alt="Mind map"></td>
    <td width="25%"><img src="docs/screenshots/whiteboard.webp" alt="Whiteboard"></td>
  </tr>
  <tr>
    <td align="center">HWP</td>
    <td align="center">Diagram</td>
    <td align="center">Mind map</td>
    <td align="center">Whiteboard</td>
  </tr>
  <tr>
    <td width="25%"><img src="docs/screenshots/chat-beside.webp" alt="Chat beside a document"></td>
    <td width="25%"><img src="docs/screenshots/chat.webp" alt="Chat"></td>
    <td width="25%"><img src="docs/screenshots/channel.webp" alt="Channels"></td>
    <td width="25%"><img src="docs/screenshots/calendar.webp" alt="Calendar"></td>
  </tr>
  <tr>
    <td align="center">Chat beside a document</td>
    <td align="center">Chat</td>
    <td align="center">Channels</td>
    <td align="center">Calendar</td>
  </tr>
</table>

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
$env:RUSTY_OFFICE_WEB = "$pwd\dist\web"
.\target\debug\rusty-office.exe --demo
```

Leave out `--demo` to sign in to your own Teams account. The first sync can take a few minutes; chats appear while it runs.

If your account belongs to more than one organization, an organization button appears above the chat list. Each organization keeps its own local copy, and the calendar is always your own organization's.

**VS Code extension**, for documents only. Its icon in the Activity Bar has buttons to make or open a file:

```powershell
New-Item -ItemType Junction vscode\web -Target "$pwd\dist\web"
code --extensionDevelopmentPath="$pwd\vscode"
```

To install it instead, pack it into one file. VS Code reads this file as an extension. Both commands stop if a packed file still contains this computer's folder names:

```powershell
npm run build:release     # makes dist\rusty-office-win-x64.zip, the Windows app
npm run package:vsix      # makes dist\rusty-office-win32-x64.vsix
code --install-extension dist\rusty-office-win32-x64.vsix
```

## Updates

This lists the projects in `NOTICE.md` that have something newer, with a link to the changes. It changes nothing. Run it in `hub`:

```powershell
npm run check:updates
```

`used` and `newest` are what you have and the latest there is. `version` and `release` show the same for the version numbers of the Craft apps and Rusty Teams. A project can show "update" with the same number, because it changed since that release. A release can also be older than what you use, even with a higher number, so check its date before you upgrade.

"update" for Noto, rhwp or draw.io does not always mean you should upgrade. IeumOffice sets the rhwp and draw.io versions, so those arrive with a newer IeumOffice.

## Folders

| Folder | Contents |
|---|---|
| `hub/web` | The window, the editor page and the Teams page |
| `hub/crates` | The Windows app, our own editors and the Teams program |
| `hub/vscode` | The VS Code extension |
| `hub/vendor` | Copies of the projects that Rusty Office builds on |
| `hub/scripts` | Build and update-check scripts |

## Limits

- The Teams part uses the services behind the Teams web app, not a public Microsoft API. They can change, and your organisation may not allow it.
- Password-protected Hangul files open, but cannot be saved.
- Files that a sensitivity label encrypts cannot be edited here. The app says so and offers to open them in their own app, such as PowerPoint. Labels without encryption do not matter.
- PowerPoint files with a password also open only in their own app.
- Text recognition (OCR) in PDF files is not included.

## Licence

[NOTICE.md](NOTICE.md) lists the projects Rusty Office builds on. Rusty Office is not affiliated with Microsoft.
