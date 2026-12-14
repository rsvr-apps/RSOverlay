//! The notification history, kept across restarts in
//! `notification-history.jsonl` next to config.toml. Saved a few
//! seconds after it changes (Clear empties the file too).

use rsoverlay_ui::views::DevView;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tracing::warn;

pub struct NotifHistory {
    path: PathBuf,
    saved: u64,
    checked: Instant,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl NotifHistory {
    /// Read the saved history into `dev`.
    pub fn open(dev: &mut DevView) -> Self {
        let path = rsoverlay_core::config::Config::default_path().with_file_name("notification-history.jsonl");
        if let Ok(text) = std::fs::read_to_string(&path) {
            dev.restore_history(&text, unix_now());
            tracing::info!("notification history: {} kept from before", dev.history_len());
        }
        Self { path, saved: dev.history_generation(), checked: Instant::now() }
    }

    /// Every frame: saves when the history changed, at most every 3 s.
    pub fn tick(&mut self, dev: &DevView) {
        if self.checked.elapsed() >= Duration::from_secs(3) {
            self.checked = Instant::now();
            self.flush(dev);
        }
    }

    pub fn flush(&mut self, dev: &DevView) {
        if dev.history_generation() == self.saved {
            return;
        }
        self.saved = dev.history_generation();
        let text = dev.history_text();
        let res = if text.is_empty() {
            match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        } else {
            // Written whole, then swapped in: a crash never leaves half a file.
            let tmp = self.path.with_extension("jsonl.tmp");
            std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &self.path))
        };
        if let Err(e) = res {
            warn!("saving notification history: {e}");
        }
    }
}
