# <img src="https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/hub/vscode/icon.png" width="40" alt=""> Rusty Office

Open and edit Office documents, PDFs, Hangul files, mind maps, diagrams, and whiteboards directly inside VS Code.

Rusty Office is a wrapper around the ArtCraft document editors ([WordCraft](https://github.com/storytold/wordcraft), [GridCraft](https://github.com/storytold/gridcraft), [DeckCraft](https://github.com/storytold/deckcraft), and [PdfCraft](https://github.com/storytold/pdfcraft)), [rhwp](https://github.com/edwardkim/rhwp), and components from [IeumOffice](https://github.com/pblsketch/ieumoffice).

> **Preview:** This extension is an early release. Back up important files before editing them.

## Demo video

[Watch the VS Code extension preview video](https://github.com/user-attachments/assets/6b4c7965-137c-4686-8e22-f45b7caac587) (uses sample data and is sped up).

## Why use Rusty Office

- **One extension for 10+ formats:** Edit Word, Excel, PowerPoint, PDF, Hangul (HWP and HWPX), XMind, draw.io, and whiteboard files in one place.
- **No external software required:** All editors are built in. You do not need Microsoft Office, Hancom Office, or LibreOffice installed.
- **Fast and local:** Most editors are written in Rust and compiled to WebAssembly (a fast format that runs directly inside VS Code).
- **Private and offline:** Your files stay on your computer. The extension needs no account and sends no document data to external servers.
- **Native VS Code experience:** Matches your VS Code light or dark theme, uses your installed Windows fonts, and supports English, Korean, and Japanese menus. The Hangul editor's menus are in Korean only.

## Supported formats

### Opened by default

Click any of these files in the VS Code Explorer to open it in Rusty Office:

| Format | Extensions | Create new |
|---|---|---|
| Word | `.docx`, `.docm`, `.dotx`, `.doc`, `.odt`, `.rtf` | Yes (`.docx`) |
| Excel | `.xlsx`, `.xlsm`, `.xltx`, `.xls`, `.ods` | Yes (`.xlsx`) |
| PowerPoint | `.pptx`, `.potx`, `.ppsx`, `.ppt` | Yes (`.pptx`) |
| PDF | `.pdf` | No |
| Hangul | `.hwp`, `.hwpx` | Yes (`.hwp`) |
| Mind map | `.xmind` | Yes (`.xmind`) |
| Diagram | `.drawio`, `.dio` | Yes (`.drawio`) |
| Whiteboard | `.whiteboard` | Yes (`.whiteboard`) |

Legacy formats (such as `.doc`, `.xls`, or `.ppt`) may save as a new copy in a modern format.

### Opened on request

Right-click any of these files in the Explorer, select **Open With…**, and choose **Rusty Office Editor and Preview**:

- **Markdown:** `.md`, `.markdown`
- **HTML:** `.html`, `.htm`
- **CSV:** `.csv`

## How to use

1. **Open a file:** Click any supported document in the Explorer.
2. **Create a new file:** Click the **Rusty Office** icon in the Activity Bar and select **New Document**, or run `Rusty Office: New Document` from the Command Palette (`Ctrl+Shift+P`).
3. **Save changes:** Press `Ctrl+S` as you would in any VS Code editor.

### Using alongside other extensions

If you already use another extension for a format (such as `.pdf` or `.drawio`), right-click the file, select **Open With…**, and choose **Configure default editor** to pick your preferred editor. For PDF files, VS Code may also ask which editor to use, because it has its own PDF viewer.

## Screenshots

All screenshots use sample data.

| Word | Sheet |
|---|---|
| ![Word document](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/word.webp) | ![Sheet](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/sheet.webp) |

| Slides | PDF |
|---|---|
| ![Slides](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/slides.webp) | ![PDF](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/pdf.webp) |

| Hangul (HWP) | Diagram |
|---|---|
| ![Hangul document](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/hwp.webp) | ![Diagram](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/diagram.webp) |

| Mind map | Whiteboard |
|---|---|
| ![Mind map](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/mindmap.webp) | ![Whiteboard](https://raw.githubusercontent.com/kimtth/craft-rusty-office-app-vscode/main/docs/screenshots/vscode/whiteboard.webp) |

## Requirements

- 64-bit Windows (`win32-x64`)
- VS Code 1.95 or newer

## Known limitations

- **Hangul headers and footers:** Double-click a header or footer before typing in it. Typing after a single click can show a warning.
- **Password-protected Hangul files:** You can open and read them, but you cannot save changes.
- **Password-protected PowerPoint files:** They cannot be edited in Rusty Office. The extension offers to open them in your default external app.
- **Encrypted sensitivity labels:** Files encrypted by a Microsoft 365 sensitivity label (a security tag that restricts who can open a file) cannot be edited here. Unencrypted labels work normally.
- **No PDF OCR:** Optical Character Recognition (converting scanned images into selectable text) is not included.
- **Documents only:** This extension does not include Microsoft Teams chat or calendar. For Teams integration, see the standalone Windows app in the [GitHub repository](https://github.com/kimtth/craft-rusty-office-app-vscode).

## Credits

Rusty Office is built on these open-source projects:

| Project | Used for | License |
|---|---|---|
| [WordCraft](https://github.com/storytold/wordcraft) | Word documents | MIT or Apache-2.0 |
| [GridCraft](https://github.com/storytold/gridcraft) | Excel workbooks | MIT or Apache-2.0 |
| [DeckCraft](https://github.com/storytold/deckcraft) | PowerPoint presentations | MIT or Apache-2.0 |
| [PdfCraft](https://github.com/storytold/pdfcraft) | PDF files | MIT or Apache-2.0 |
| [rhwp](https://github.com/edwardkim/rhwp) | Hangul documents | MIT |
| [draw.io](https://github.com/jgraph/drawio) | Diagrams | Apache-2.0 |
| [IeumOffice](https://github.com/pblsketch/ieumoffice) | Whiteboard format, file icons, blank documents | Apache-2.0 |
| [Material Symbols](https://github.com/google/material-design-icons) | Menu and toolbar icons | Apache-2.0 |
| [craft-i18n](https://github.com/storytold/craft-i18n) | Korean and Japanese menus | Apache-2.0 |
| [Noto Sans CJK](https://github.com/notofonts/noto-cjk) | Backup font for text | SIL OFL 1.1 |
| [Inter](https://github.com/rsms/inter) | Menu font | SIL OFL 1.1 |

## License

Rusty Office is dual-licensed under MIT or Apache-2.0. See [NOTICE.md](https://github.com/kimtth/craft-rusty-office-app-vscode/blob/main/NOTICE.md) for third-party notices, or visit the [source repository](https://github.com/kimtth/craft-rusty-office-app-vscode).

Rusty Office is not affiliated with Microsoft. Word, Excel, PowerPoint, and Microsoft 365 are trademarks of Microsoft.
