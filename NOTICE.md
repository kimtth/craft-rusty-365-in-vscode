# Third-party notices

Rusty 365's own code is under the MIT licence or the Apache License 2.0, at your choice: see `LICENSE-MIT` and `LICENSE-APACHE`.

It builds on the projects below. Their licence texts are in the folders named here, or come with the files that the build downloads.

| Project | Used for | Licence | Where |
|---|---|---|---|
| [WordCraft](https://github.com/storytold/wordcraft) | Word documents | MIT or Apache-2.0 | `hub/vendor/wordcraft` |
| [GridCraft](https://github.com/storytold/gridcraft) | Excel workbooks | MIT or Apache-2.0 | `hub/vendor/gridcraft` |
| [DeckCraft](https://github.com/storytold/deckcraft) | PowerPoint presentations | MIT or Apache-2.0 | `hub/vendor/deckcraft` |
| [PdfCraft](https://github.com/storytold/pdfcraft) | PDF files | MIT or Apache-2.0 | `hub/vendor/pdfcraft` |
| [Rusty Teams](https://github.com/danieldaeschle/rusty-teams) | Teams chats and calendar, menu icons | MIT | `hub/vendor/rusty-teams` |
| [IeumOffice](https://github.com/pblsketch/ieumoffice) | Whiteboard format, file icons, blank documents | Apache-2.0 | `hub/vendor/ieumoffice` |
| [rhwp](https://github.com/edwardkim/rhwp) | Hangul documents | MIT | `hub/vendor/ieumoffice/vendor/rhwp-core`, and downloaded by the build |
| [draw.io](https://github.com/jgraph/drawio) | Diagrams | Apache-2.0 | Downloaded by the build |
| [craft-i18n](https://github.com/storytold/craft-i18n) | Korean and Japanese menus | Apache-2.0 | Downloaded by the build |
| [Noto Sans CJK](https://github.com/notofonts/noto-cjk) | Text on a computer without the Windows fonts | SIL OFL 1.1 | Downloaded by the build |
| [Inter](https://github.com/rsms/inter) | Menu text | SIL OFL 1.1 | Downloaded by the build |

`hub/scripts/vendor.ps1` and `hub/scripts/vendor-fonts.mjs` make every change to the copied projects. `hub/vendor/sources.json` lists the exact version of each.

Rusty 365 is not affiliated with Microsoft. Word, Excel, PowerPoint and Teams are trademarks of Microsoft.
