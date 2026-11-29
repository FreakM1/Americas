//! What the F1 menu (`host/menu.rs`) saves, and how the next start applies it.
//!
//! The file is `%LOCALAPPDATA%\VIctory\menu-settings.txt` (`VICTORY_MENU_FILE` names another):
//! lines `KEY=value`, `#` starts a comment, an EMPTY value means "remove this variable". At the
//! start of `run`, `warm` and `shaders` the emulator applies every line over the environment the
//! launcher (`Play-Freak.cmd`, the start screen) made, so the menu wins over the start screen:
//! menu F1 > start screen > the script's defaults. Only the keys in [`KEYS`] are applied (the
//! variables of the menu's own rows); any other line is ignored with a note in the log.
//!
//! Pure `std`: the start screen's "In-game menu overrides: N" line counts the same lines
//! (`launcher\Freak-Launcher.ps1`), and "Clear in-game overrides" archives the file as
//! [`archive`] does.
//!
//! The menu's idea and its file format are those of the VIctory-NVIDIA repository's F1 menu
//! (trustno1-coder, GPL-3.0-or-later), which keeps `victory-settings.txt` the same way.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The variables the menu's rows set: the only ones the file may change. (Every row's variables
/// are in it: a test in `host/menu.rs` checks.)
pub const KEYS: &[&str] = &[
    "VICTORY_FRAME_INTERVAL_MS",
    "VICTORY_FRAME_INTERVAL_US",
    "VICTORY_FPS_LINE",
    "VICTORY_PANEL",
    "VICTORY_FULLSCREEN",
    "VICTORY_MOUSE_CAPTURE",
    "VICTORY_MNK",
    "VICTORY_IME_ENGLISH",
    "VICTORY_MENU_CONSOLE",
    "VICTORY_NATIVE_1440P",
    "VICTORY_RENDER_1080P",
    "VICTORY_RENDER_SCALE",
    "VICTORY_OWN_UPSCALER",
    "VICTORY_AMBIENT",
    "VICTORY_AMBIENT_SPECULAR",
    "VICTORY_AMBIENT_AIR",
    "VICTORY_BVH_BUILDER",
    "VICTORY_WATER_SKIP",
    "VICTORY_LEAVE_OUT",
    "VICTORY_EARLY_DEPTH",
    "VICTORY_TEXTURE_SHARE",
];

/// The console variable: `series-x` or `series-s` (the menu's CONSOLE row; it replaces `--console`).
pub const CONSOLE: &str = "VICTORY_MENU_CONSOLE";

/// The file: `VICTORY_MENU_FILE`, else `%LOCALAPPDATA%\VIctory\menu-settings.txt`.
pub fn file() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("VICTORY_MENU_FILE").or_else(|| set("LOCALAPPDATA").map(|d| d.join("VIctory").join("menu-settings.txt")))
}

/// Whether a value may be applied: printable ASCII, not long.
fn value_ok(value: &str) -> bool {
    value.len() <= 256 && value.bytes().all(|b| (0x20..0x7F).contains(&b))
}

/// The `KEY=value` lines of `text` in order, a later line of a key replacing an earlier one.
pub fn parse(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim().to_owned(), value.trim().to_owned());
        if key.is_empty() {
            continue;
        }
        out.retain(|(k, _)| *k != key);
        out.push((key, value));
    }
    out
}

/// The lines saved in `path` (none if it is not there).
pub fn read(path: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default()
}

/// How many overrides the file holds now (the start screen shows the same number).
pub fn count() -> usize {
    file().map_or(0, |p| read(&p).len())
}

/// Writes `entries` as the file (through a temporary file and a rename); no entries: the file is
/// removed, so that "no overrides" is "no file".
pub fn write(path: &Path, entries: &[(String, String)]) -> io::Result<()> {
    if entries.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = String::from(
        "# Saved by the F1 menu in the game. Applied OVER the start screen's choices at every start.\r\n\
         # KEY=value; an empty value removes the variable. Delete this file (or use the start\r\n\
         # screen's Clear in-game overrides, or the menu's RESET) to go back to the start screen.\r\n",
    );
    for (k, v) in entries {
        text.push_str(&format!("{k}={v}\r\n"));
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Saves `key=value` (an empty value: remove it at the next start) in the file at `path`, the
/// other lines kept.
pub fn set(path: &Path, key: &str, value: &str) -> io::Result<()> {
    let mut entries = read(path);
    entries.retain(|(k, _)| k != key);
    entries.push((key.to_owned(), value.to_owned()));
    write(path, &entries)
}

/// Moves the file aside as `menu-settings.<seconds>.bak` (nothing is deleted); where it went.
pub fn archive(path: &Path) -> io::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let to = path.with_file_name(format!("menu-settings.{secs}.bak"));
    std::fs::rename(path, &to)?;
    Ok(Some(to))
}

/// What the variables were before the file changed them (`None`: not set).
static ORIGINALS: OnceLock<HashMap<String, Option<String>>> = OnceLock::new();

/// What `var` was in the environment BEFORE this start applied the file: what the next start has
/// without the file (the menu's RESET shows it).
pub fn original(var: &str) -> Option<String> {
    match ORIGINALS.get().and_then(|m| m.get(var)) {
        Some(was) => was.clone(),
        None => std::env::var(var).ok(),
    }
}

/// What [`apply`] did.
#[derive(Debug, Default)]
pub struct Applied {
    /// The lines applied (key, value; empty: removed).
    pub applied: Vec<(String, String)>,
    /// What was left alone, and why.
    pub ignored: Vec<String>,
    /// Whether the console of this start is the Series S (the file's choice, else the command line's).
    pub series_s: bool,
}

/// Applies `entries` to the environment. `series_s_asked`: the console the command line asked
/// for. A render scale of 1.0 or more is never applied on the Series S (it closes the game).
///
/// # Safety
/// Changes the environment: nothing else may read or write it at the same time (the start of
/// `main`, before any thread of ours).
pub unsafe fn apply_entries(entries: &[(String, String)], series_s_asked: bool) -> Applied {
    let mut done = Applied { series_s: series_s_asked, ..Applied::default() };
    if let Some((_, c)) = entries.iter().find(|(k, _)| k == CONSOLE) {
        done.series_s = c.eq_ignore_ascii_case("series-s");
    }
    let mut originals = HashMap::new();
    for (key, value) in entries {
        if !KEYS.contains(&key.as_str()) {
            done.ignored.push(format!("{key}: not a setting of the menu"));
            continue;
        }
        if !value_ok(value) {
            done.ignored.push(format!("{key}: a value that is not plain text"));
            continue;
        }
        if key == "VICTORY_RENDER_SCALE" && done.series_s && value.parse::<f32>().is_ok_and(|v| v >= 0.99) {
            done.ignored.push(format!("{key}={value}: never 1.0 or more on the Series S"));
            continue;
        }
        originals.insert(key.clone(), std::env::var(key).ok());
        // SAFETY: forwarded from this function's contract.
        unsafe {
            if value.is_empty() {
                std::env::remove_var(key);
            } else {
                std::env::set_var(key, value);
            }
        }
        done.applied.push((key.clone(), value.clone()));
    }
    let _ = ORIGINALS.set(originals);
    done
}

/// Reads the file and applies it ([`apply_entries`]); nothing if there is none.
///
/// # Safety
/// As [`apply_entries`].
pub unsafe fn apply(series_s_asked: bool) -> Applied {
    let entries = file().map(|p| read(&p)).unwrap_or_default();
    // SAFETY: forwarded from this function's contract.
    unsafe { apply_entries(&entries, series_s_asked) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_in_order_and_a_later_one_wins() {
        let got = parse("# c\r\nA=1\r\n\r\nB=\r\n ; x\r\nA = 2\r\nnoequals\r\n=3\r\n");
        assert_eq!(got, vec![("B".to_owned(), String::new()), ("A".to_owned(), "2".to_owned())]);
    }

    #[test]
    fn saving_keeps_the_other_lines_and_no_lines_is_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("menu-settings.txt");
        set(&path, "VICTORY_PANEL", "1").unwrap();
        set(&path, "VICTORY_AMBIENT", "").unwrap();
        set(&path, "VICTORY_PANEL", "").unwrap();
        let got = read(&path);
        assert_eq!(got, vec![("VICTORY_AMBIENT".to_owned(), String::new()), ("VICTORY_PANEL".to_owned(), String::new())]);
        assert!(std::fs::read_to_string(&path).unwrap().contains("VICTORY_AMBIENT=\r\n"));
        let moved = archive(&path).unwrap().expect("moved");
        assert!(!path.exists() && moved.exists());
        assert_eq!(archive(&path).unwrap(), None);
        write(&path, &[]).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn only_the_menus_variables_apply_and_empty_removes() {
        // SAFETY: the variables are this test's own, and no other test reads them.
        unsafe {
            std::env::set_var("VICTORY_FOG_TEST_UNUSED", "x");
            std::env::set_var("VICTORY_AMBIENT_AIR", "1.5");
            std::env::set_var("VICTORY_LEAVE_OUT", "keep");
            let entries = vec![
                ("VICTORY_AMBIENT_AIR".to_owned(), String::new()),
                ("VICTORY_EARLY_DEPTH".to_owned(), "1".to_owned()),
                ("PATH".to_owned(), "C:\\evil".to_owned()),
                ("VICTORY_LEAVE_OUT".to_owned(), "a\nb".to_owned()),
                ("VICTORY_RENDER_SCALE".to_owned(), "1.0".to_owned()),
                ("VICTORY_OWN_UPSCALER".to_owned(), "1".to_owned()),
            ];
            let done = apply_entries(&entries, true);
            assert!(std::env::var("VICTORY_AMBIENT_AIR").is_err());
            assert_eq!(std::env::var("VICTORY_EARLY_DEPTH").as_deref(), Ok("1"));
            assert_eq!(std::env::var("VICTORY_LEAVE_OUT").as_deref(), Ok("keep"));
            assert!(std::env::var("VICTORY_RENDER_SCALE").is_err(), "1.0 on Series S is refused");
            assert_eq!(done.applied.len(), 3);
            assert_eq!(done.ignored.len(), 3);
            assert!(done.series_s);
            std::env::remove_var("VICTORY_EARLY_DEPTH");
            std::env::remove_var("VICTORY_OWN_UPSCALER");
            std::env::remove_var("VICTORY_LEAVE_OUT");
            std::env::remove_var("VICTORY_FOG_TEST_UNUSED");
        }
    }

    #[test]
    fn the_textures_level_is_a_key_that_saves_and_applies() {
        assert!(KEYS.contains(&"VICTORY_TEXTURE_SHARE"));
        assert_eq!(KEYS.len(), 21, "the launcher's options-menu.json lists the same keys");
        let mut seen = std::collections::HashSet::new();
        assert!(KEYS.iter().all(|k| seen.insert(*k)), "a key twice");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("menu-settings.txt");
        set(&path, "VICTORY_TEXTURE_SHARE", "50").unwrap();
        assert_eq!(read(&path), vec![("VICTORY_TEXTURE_SHARE".to_owned(), "50".to_owned())]);
        // 100% is saved as an empty value (removes the variable), like the other defaults.
        set(&path, "VICTORY_TEXTURE_SHARE", "").unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("VICTORY_TEXTURE_SHARE=\r\n"));
        // SAFETY: the variable is this test's own.
        unsafe {
            let done = apply_entries(&[("VICTORY_TEXTURE_SHARE".to_owned(), "25".to_owned())], false);
            assert_eq!(done.applied.len(), 1);
            assert_eq!(std::env::var("VICTORY_TEXTURE_SHARE").as_deref(), Ok("25"));
            std::env::remove_var("VICTORY_TEXTURE_SHARE");
        }
    }

    #[test]
    fn the_file_chooses_the_console() {
        // SAFETY: only reads and writes the process environment of this test's own variable.
        let done = unsafe { apply_entries(&[(CONSOLE.to_owned(), "series-x".to_owned())], true) };
        assert!(!done.series_s);
        // SAFETY: as above.
        unsafe { std::env::remove_var(CONSOLE) };
    }
}
