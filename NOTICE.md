# Third-party notices

Rusty Office's own code is under the MIT licence or the Apache License 2.0, at your choice: see `LICENSE-MIT` and `LICENSE-APACHE`.

It builds on the projects below. Their licence texts are in the folders named here, or come with the files that the build downloads.

| Project | Version | Used for | Licence | Where |
|---|---|---|---|---|
| [WordCraft](https://github.com/storytold/wordcraft) | 0.22.0 (`e059dd7`) | Word documents | MIT or Apache-2.0 | `hub/vendor/wordcraft` |
| [GridCraft](https://github.com/storytold/gridcraft) | 0.20.0 (`7dc18bc`) | Excel workbooks | MIT or Apache-2.0 | `hub/vendor/gridcraft` |
| [DeckCraft](https://github.com/storytold/deckcraft) | 0.20.0 nightly (`54bbcbd`) | PowerPoint presentations | MIT or Apache-2.0 | `hub/vendor/deckcraft` |
| [PdfCraft](https://github.com/storytold/pdfcraft) | 0.23.1 (`8df5cf3`) | PDF files | MIT or Apache-2.0 | `hub/vendor/pdfcraft` |
| [Rusty Teams](https://github.com/danieldaeschle/rusty-teams) | 0.12.0 (`ce8c7e8`) | Teams chats and calendar, a few icons | MIT | `hub/vendor/rusty-teams` |
| [Material Symbols](https://github.com/google/material-design-icons) | | Menu and toolbar icons | Apache-2.0 | `hub/vendor/rusty-teams/crates/app/assets/symbols` |
| [IeumOffice](https://github.com/pblsketch/ieumoffice) | 0.14.4 (`cebd02d`) | Whiteboard format, file icons, blank documents | Apache-2.0 | `hub/vendor/ieumoffice` |
| [rhwp](https://github.com/edwardkim/rhwp) | 0.9.1 (`981ce66`), patched by IeumOffice | Hangul documents | MIT | `hub/vendor/ieumoffice/vendor/rhwp-core`, and downloaded by the build |
| [draw.io](https://github.com/jgraph/drawio) | 32.6.9 | Diagrams | Apache-2.0 | Downloaded by the build |
| [craft-i18n](https://github.com/storytold/craft-i18n) | `78acd5c` | Korean and Japanese menus | Apache-2.0 | Downloaded by the build |
| [Noto Sans CJK](https://github.com/notofonts/noto-cjk) | `165c01b` | Text on a computer without the Windows fonts | SIL OFL 1.1 | Downloaded by the build |
| [Inter](https://github.com/rsms/inter) | From [craft-fonts](https://github.com/storytold/craft-fonts) `0a3de26` | Menu text | SIL OFL 1.1 | Downloaded by the build |

A code in `this form` is the Git commit used. `hub/scripts/vendor.ps1` and `hub/scripts/vendor-fonts.mjs` make every change to the copied projects. `hub/vendor/sources.json` lists their full commits.

The Windows app and the VS Code extension carry the licence texts, including those of the Rust libraries, in `web/licenses`.

Rusty Office is not affiliated with Microsoft. Word, Excel, PowerPoint and Teams are trademarks of Microsoft.
