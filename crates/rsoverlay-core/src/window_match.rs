//! Finding a window again: which open window is the one a panel showed
//! before (its app restarted, a layout or the last session reopened),
//! and where a window was the last time it was open.
//!
//! A window is known by its program (`Discord.exe`) and its title.
//! Titles change ("Discord — #general" becomes "Discord — #random"), so
//! the program counts most; the title then picks between several windows
//! of one program. A known program never matches a different one, however
//! alike the titles: a browser tab called "Discord" isn't Discord.

use crate::layouts::LayoutPanel;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Characters of the title compared when the whole title differs.
const TITLE_HEAD: usize = 12;
/// Windows remembered in `window-places.toml`; the oldest go first.
pub const MAX_PLACES: usize = 40;

/// An open window that could be the one we're looking for.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub id: isize,
    /// Its program, when we could read it (not for elevated apps).
    pub app: Option<&'a str>,
    pub title: &'a str,
}

fn same_app(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn head(t: &str) -> String {
    t.chars().take(TITLE_HEAD).collect()
}

/// How well `(app, title)` describes a window of `cand_app` titled
/// `cand_title`: higher is better, `None` = not this window. `only` =
/// it's the only open window of its program.
fn score(app: Option<&str>, title: &str, cand_app: Option<&str>, cand_title: &str, only: bool) -> Option<u8> {
    let h = head(title);
    let prefix = !h.is_empty() && cand_title.starts_with(&h);
    match (app.filter(|a| !a.is_empty()), cand_app) {
        (Some(a), Some(c)) if !same_app(a, c) => None,
        (Some(_), Some(_)) => {
            if cand_title == title {
                Some(6)
            } else if prefix {
                Some(5)
            } else if only {
                // One window of that program: it's this one, whatever
                // the title says now.
                Some(4)
            } else {
                None
            }
        }
        // One side's program isn't known: the title has to do.
        _ => {
            if cand_title == title {
                Some(3)
            } else if prefix {
                Some(1)
            } else {
                None
            }
        }
    }
}

/// The open window that is the one saved as `(app, title)`, if any.
/// `app` may be empty (saved before programs were recorded). Ties go
/// to the first candidate.
pub fn best_match(app: &str, title: &str, cands: &[Candidate]) -> Option<isize> {
    let app = Some(app).filter(|a| !a.is_empty());
    let mut best: Option<(u8, isize)> = None;
    for c in cands {
        let only = c.app.is_some_and(|ca| cands.iter().filter(|o| o.app.is_some_and(|oa| same_app(oa, ca))).count() == 1);
        if let Some(s) = score(app, title, c.app, c.title, only) {
            if best.is_none_or(|(b, _)| s > b) {
                best = Some((s, c.id));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Where one window was when it was last open: its panel as a layout
/// stores it, and when that was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub used_unix: u64,
    pub panel: LayoutPanel,
}

/// Every window's last place, so a window opened again comes back where
/// it was even without a saved layout. Stored in `window-places.toml`
/// next to `layouts.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlaces {
    pub places: Vec<Place>,
}

impl WindowPlaces {
    pub fn path() -> PathBuf {
        crate::Config::default_path().with_file_name("window-places.toml")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context("creating config dir")?;
        }
        let text = toml::to_string_pretty(self).context("serialize window places")?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).context("write window places")?;
        std::fs::rename(&tmp, path).context("commit window places")?;
        Ok(())
    }

    /// Remember `panel` (a window or a monitor) as its window's place.
    /// True if anything changed.
    pub fn remember(&mut self, panel: &LayoutPanel, now_unix: u64) -> bool {
        if panel.kind == "widgets" {
            return false;
        }
        let same = |p: &Place| p.panel.kind == panel.kind && same_app(&p.panel.app, &panel.app) && p.panel.title == panel.title && p.panel.monitor == panel.monitor;
        if let Some(p) = self.places.iter_mut().find(|p| same(p)) {
            if p.panel == *panel {
                return false;
            }
            p.panel = panel.clone();
            p.used_unix = now_unix;
            return true;
        }
        self.places.push(Place { used_unix: now_unix, panel: panel.clone() });
        if self.places.len() > MAX_PLACES {
            if let Some(oldest) = self.places.iter().enumerate().min_by_key(|(_, p)| p.used_unix).map(|(i, _)| i) {
                self.places.remove(oldest);
            }
        }
        true
    }

    /// The last place of a window of `app` titled `title`: the same
    /// program and title, else the same program's most recent window
    /// (titles change), else, for windows whose program we can't read,
    /// the same title.
    pub fn window(&self, app: &str, title: &str) -> Option<&LayoutPanel> {
        let windows = || self.places.iter().filter(|p| p.panel.kind == "window");
        if app.is_empty() {
            return windows().filter(|p| p.panel.title == title).max_by_key(|p| p.used_unix).map(|p| &p.panel);
        }
        let mine = || windows().filter(|p| same_app(&p.panel.app, app));
        mine()
            .find(|p| p.panel.title == title)
            .or_else(|| {
                let h = head(title);
                mine().filter(|p| !h.is_empty() && p.panel.title.starts_with(&h)).max_by_key(|p| p.used_unix)
            })
            .or_else(|| mine().max_by_key(|p| p.used_unix))
            .map(|p| &p.panel)
    }

    /// The last place of monitor `index`.
    pub fn monitor(&self, index: u32) -> Option<&LayoutPanel> {
        self.places.iter().filter(|p| p.panel.kind == "monitor" && p.panel.monitor == index).max_by_key(|p| p.used_unix).map(|p| &p.panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: isize, app: &'static str, title: &'static str) -> Candidate<'static> {
        Candidate { id, app: Some(app).filter(|a| !a.is_empty()), title }
    }

    #[test]
    fn a_restarted_app_is_found_by_its_program_whatever_its_title() {
        let open = [c(1, "chrome.exe", "Discord - Google Chrome"), c(2, "Discord.exe", "#random | My Server - Discord")];
        assert_eq!(best_match("Discord.exe", "#general | My Server - Discord", &open), Some(2));
    }

    #[test]
    fn another_program_never_matches_even_with_the_same_title() {
        let open = [c(1, "chrome.exe", "Discord")];
        assert_eq!(best_match("Discord.exe", "Discord", &open), None);
    }

    #[test]
    fn several_windows_of_one_program_are_told_apart_by_title() {
        let open = [c(1, "notepad.exe", "todo.txt - Notepad"), c(2, "notepad.exe", "notes.txt - Notepad")];
        assert_eq!(best_match("notepad.exe", "notes.txt - Notepad", &open), Some(2));
        assert_eq!(best_match("notepad.exe", "todo.txt - Notepad (changed)", &open), Some(1), "same leading text");
        assert_eq!(best_match("notepad.exe", "other.txt - Notepad", &open), None, "neither is it");
    }

    #[test]
    fn program_names_are_compared_without_case() {
        assert_eq!(best_match("DISCORD.EXE", "x", &[c(5, "Discord.exe", "y")]), Some(5));
    }

    #[test]
    fn old_layouts_without_a_program_match_by_title_like_before() {
        let open = [c(1, "a.exe", "rekordbox 7.0.1 - Deck A"), c(2, "b.exe", "Notes")];
        assert_eq!(best_match("", "Notes", &open), Some(2));
        assert_eq!(best_match("", "rekordbox 7.0.0", &open), Some(1), "same first 12 characters");
        assert_eq!(best_match("", "Spotify", &open), None);
    }

    #[test]
    fn a_window_whose_program_cant_be_read_still_matches_by_title() {
        let open = [c(1, "", "Task Manager")];
        assert_eq!(best_match("Taskmgr.exe", "Task Manager", &open), Some(1));
    }

    fn panel(kind: &str, app: &str, title: &str, width: f32) -> LayoutPanel {
        LayoutPanel { kind: kind.into(), app: app.into(), title: title.into(), width, ..Default::default() }
    }

    #[test]
    fn a_window_comes_back_to_its_last_place() {
        let mut w = WindowPlaces::default();
        assert!(w.remember(&panel("window", "Discord.exe", "#general - Discord", 0.8), 10));
        assert!(!w.remember(&panel("window", "Discord.exe", "#general - Discord", 0.8), 20), "nothing new");
        assert!(w.remember(&panel("window", "Discord.exe", "#general - Discord", 1.1), 30), "moved");
        assert_eq!(w.places.len(), 1);
        assert_eq!(w.window("Discord.exe", "#general - Discord").map(|p| p.width), Some(1.1));
        assert_eq!(w.window("discord.exe", "Friends - Discord").map(|p| p.width), Some(1.1), "same program, new title");
        assert_eq!(w.window("chrome.exe", "#general - Discord"), None);
    }

    #[test]
    fn the_title_picks_between_windows_of_one_program() {
        let mut w = WindowPlaces::default();
        w.remember(&panel("window", "notepad.exe", "todo.txt - Notepad", 0.5), 10);
        w.remember(&panel("window", "notepad.exe", "notes.txt - Notepad", 0.7), 20);
        assert_eq!(w.window("notepad.exe", "todo.txt - Notepad").map(|p| p.width), Some(0.5));
        assert_eq!(w.window("notepad.exe", "new.txt - Notepad").map(|p| p.width), Some(0.7), "most recent");
    }

    #[test]
    fn monitors_and_unknown_programs_are_remembered_too_but_not_widgets() {
        let mut w = WindowPlaces::default();
        let mut m = panel("monitor", "", "", 1.4);
        m.monitor = 1;
        w.remember(&m, 1);
        w.remember(&panel("window", "", "Task Manager", 0.6), 2);
        assert!(!w.remember(&panel("widgets", "", "", 0.3), 3));
        assert_eq!(w.monitor(1).map(|p| p.width), Some(1.4));
        assert_eq!(w.monitor(0), None);
        assert_eq!(w.window("", "Task Manager").map(|p| p.width), Some(0.6));
    }

    #[test]
    fn the_oldest_place_goes_when_full_and_the_file_round_trips() {
        let mut w = WindowPlaces::default();
        for i in 0..=MAX_PLACES {
            w.remember(&panel("window", "app.exe", &format!("w{i}"), 0.5), 100 + i as u64);
        }
        assert_eq!(w.places.len(), MAX_PLACES);
        assert!(w.places.iter().all(|p| p.panel.title != "w0"));
        let dir = std::env::temp_dir().join(format!("rso-places-{}", std::process::id()));
        let p = dir.join("window-places.toml");
        w.save(&p).unwrap();
        assert_eq!(WindowPlaces::load(&p), w);
        let _ = std::fs::remove_dir_all(dir);
    }
}
