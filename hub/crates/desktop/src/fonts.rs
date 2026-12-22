//! The fonts installed on this computer, by the names Windows lists them under.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

const LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// Windows' name of each font, such as `Yu Gothic Bold (TrueType)`, and its file.
static FONTS: LazyLock<BTreeMap<String, PathBuf>> = LazyLock::new(|| {
    let folder = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()))
        .join("Fonts");
    let mut fonts = BTreeMap::new();
    let mut read = |root: &Key| {
        let Ok(values) = root
            .open(LIST)
            .and_then(|key| key.values().map(Iterator::collect::<Vec<_>>))
        else {
            return;
        };
        for (name, value) in values {
            if let Ok(file) = String::try_from(value) {
                // The user's own fonts have a full path, which `join` keeps as it is.
                fonts.insert(name, folder.join(file));
            }
        }
    };
    read(LOCAL_MACHINE);
    read(CURRENT_USER);
    fonts
});

fn file_name(path: &PathBuf) -> Option<&str> {
    path.file_name()?.to_str()
}

/// `{ "Yu Gothic Bold (TrueType)": "YuGothB.ttc", ... }`
pub fn list() -> BTreeMap<&'static str, &'static str> {
    FONTS
        .iter()
        .filter_map(|(name, path)| Some((name.as_str(), file_name(path)?)))
        .collect()
}

/// A listed font file. Nothing else can be read this way.
pub fn read(name: &str) -> Option<Vec<u8>> {
    let path = FONTS.values().find(|path| file_name(path) == Some(name))?;
    std::fs::read(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_fonts_are_read() {
        let list = list();
        let arial = list.get("Arial (TrueType)").expect("Windows has Arial");
        assert!(read(arial).is_some_and(|bytes| bytes.len() > 1000));
        assert!(read("..\\win.ini").is_none());
    }
}
