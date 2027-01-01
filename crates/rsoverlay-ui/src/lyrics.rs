//! Lyrics of the playing song, in time with it. Two ways:
//!
//! Any player, Windows and Linux, if the user allows it: the lyrics come
//! from an open database ([`rsoverlay_core::lyricsdb`]) and the system says
//! how far the song is ([`crate::media::clock`]).
//!
//! Apple Music on Windows: from its own window. This reads what it
//! shows: its lyrics pane, through UI Automation (the interface
//! screen readers use). Nothing is downloaded and no song name leaves the
//! PC; without the pane open there are no lyrics. The pane gives the lines
//! but no times. Which one is sung shows in how it scrolls: the sung line
//! always sits at the same height ([`Follow`]).
//!
//! Words are never logged.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What to show now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub prev: String,
    pub now: String,
    pub next: String,
    pub after: String,
    /// Counts lines, so a repeated line still counts as new.
    pub index: usize,
    /// False near the end of a song, where the pane can't scroll further
    /// and the line is a guess from the song's pace.
    pub sure: bool,
    /// Seconds into this line already, and how long it will about take (a
    /// guess: the player doesn't tell).
    pub into: f32,
    pub lasts: f32,
}

/// The sung line's top, below the pane's (px at 100 % scaling).
const SUNG_AT: f32 = 60.0;
/// A line this close below that spot is still scrolling in.
const ARRIVING: f32 = 20.0;
/// Line changes remembered for the pace.
const PACE_OF: usize = 8;

/// Which line is sung, from how the pane scrolls. Pure.
#[derive(Default)]
pub struct Follow {
    line: Option<usize>,
    /// Since when it's been this line.
    since: f64,
    /// The last look.
    at: f64,
    /// The last lines and the seconds they took.
    took: Vec<(usize, f64)>,
}

impl Follow {
    /// `lines`: (index, top below the pane's top) of those on screen, in
    /// order, in px at 100 % scaling. `at_end`: scrolled all the way down.
    /// Returns the sung line, and whether that's certain.
    pub fn look(&mut self, now: f64, lines: &[(usize, f32)], at_end: bool) -> Option<(usize, bool)> {
        // Paused or hidden meanwhile: don't count that time.
        if now - self.at > 2.0 {
            self.since = now;
        }
        self.at = now;
        let first = lines.first()?.0;
        let last = lines.last()?.0;
        let there = lines.iter().rev().find(|l| l.1 <= SUNG_AT + ARRIVING).map_or(first, |l| l.0);
        let line = match self.line {
            // Scrolled as far as it goes: step on at the song's pace.
            Some(cur) if at_end && cur >= there && cur <= last => match self.pace() {
                Some(p) if now - self.since >= p => (cur + 1).min(last),
                _ => cur,
            },
            _ => there,
        };
        if self.line != Some(line) {
            // One line on, seen scrolling: that's how long a line takes.
            if !at_end && self.line.is_some_and(|l| l + 1 == line) {
                self.took.push((line - 1, now - self.since));
                if self.took.len() > PACE_OF {
                    self.took.remove(0);
                }
            }
            self.line = Some(line);
            self.since = now;
        }
        Some((line, !at_end))
    }

    /// The middle of the last few lines' times.
    fn pace(&self) -> Option<f64> {
        median(self.took.iter().map(|t| t.1)).map(|p| p.clamp(1.0, 12.0))
    }

    /// How long the sung line will take, from its length and how fast the
    /// last lines went. `letters`: of any line.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn lasts(&self, letters: impl Fn(usize) -> usize) -> f32 {
        let per_letter = median(self.took.iter().map(|(l, s)| s / letters(*l).max(4) as f64)).unwrap_or(0.08);
        let n = self.line.map_or(0, letters).max(4) as f64;
        // A bit quick: better filled early than cut off by the next line.
        (n * per_letter * 0.9).clamp(0.6, 10.0) as f32
    }
}

fn median(v: impl Iterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<f64> = v.collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Stop reading this long after nobody asked.
#[cfg_attr(not(windows), allow(dead_code))]
const IDLE: Duration = Duration::from_secs(2);

#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Shared {
    /// The song to follow, and when it was last asked for.
    want: Option<(String, Instant)>,
    /// Looking songs up online is allowed.
    online: bool,
    /// The song the lyrics are of, and the lyrics: from the player's
    /// window, and from the database.
    have: Option<(String, Lyrics)>,
    found: Option<(String, Lyrics)>,
}

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads on its own thread: another program's window can take its time.
pub struct LyricsWorker {
    shared: Arc<Mutex<Shared>>,
}

/// Is this a player whose lyrics we can read?
pub fn supported(source: &str) -> bool {
    cfg!(windows) && source.contains("AppleMusic")
}

impl LyricsWorker {
    pub fn spawn() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        #[cfg(windows)]
        {
            let weak = Arc::downgrade(&shared);
            let _ = std::thread::Builder::new().name("rso-lyrics".into()).spawn(move || win::run(&weak));
        }
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().name("rso-lyrics-web".into()).spawn(move || web::run(&weak));
        Self { shared }
    }

    /// The lyrics of `song` (see [`song_key`]) right now. `online`: may it
    /// be looked up? Call it while they're on screen: nothing is read or
    /// asked otherwise.
    pub fn latest(&self, song: &str, online: bool) -> Option<Lyrics> {
        let mut s = lock(&self.shared);
        s.want = Some((song.to_owned(), Instant::now()));
        s.online = online;
        let of = |l: &Option<(String, Lyrics)>| l.as_ref().filter(|(of, _)| of == song).map(|(_, l)| l.clone());
        of(&s.have).or_else(|| of(&s.found).filter(|_| online))
    }
}

/// What a song is called here.
pub fn song_key(artist: &str, title: &str) -> String {
    format!("{artist} | {title}")
}

/// The line `pos` seconds into a song. Pure.
pub fn at(lines: &[(f64, String)], pos: f64) -> Option<Lyrics> {
    let i = lines.partition_point(|l| l.0 <= pos).checked_sub(1)?;
    let text = |i: usize| lines.get(i).map(|l| l.1.clone()).unwrap_or_default();
    let letters = lines[i].1.chars().count() as f64;
    // Until the next line, but no slower than anybody sings: a line before
    // a solo is sung long before the next one.
    let lasts = lines.get(i + 1).map_or(f64::MAX, |n| n.0 - lines[i].0).min(1.0 + letters * 0.16);
    Some(Lyrics {
        prev: if i > 0 { text(i - 1) } else { String::new() },
        now: text(i),
        next: text(i + 1),
        after: text(i + 2),
        index: i,
        sure: true,
        into: (pos - lines[i].0) as f32,
        lasts: (lasts * 0.95).max(0.3) as f32,
    })
}

/// Any player: lyrics from the database, in time by the player's clock.
mod web {
    use super::*;
    use rsoverlay_core::lyricsdb::{self, Timed};
    use std::collections::HashMap;
    use std::sync::Weak;

    const LOOK_EVERY: Duration = Duration::from_millis(100);
    /// Between questions to the player where it is.
    const CLOCK_EVERY: Duration = Duration::from_secs(1);
    /// A song has to play this long first: skipping through a list must not
    /// ask for every one (and the player's own lyrics come first).
    const SETTLE: Duration = Duration::from_millis(1500);
    /// After the database didn't answer.
    const RETRY: Duration = Duration::from_secs(60);
    /// Songs remembered.
    const KEEP: usize = 64;

    pub fn run(shared: &Weak<Mutex<Shared>>) {
        let mut known: HashMap<String, Option<Timed>> = HashMap::new();
        let mut song = (String::new(), Instant::now());
        let mut clock: Option<(Instant, f64)> = None;
        let (mut clock_at, mut ask_at) = (Instant::now(), Instant::now());
        // Exits once the worker (the only strong owner) is dropped.
        while let Some(s) = shared.upgrade() {
            let want = {
                let s = lock(&s);
                let shown = |w: &(String, Instant)| s.have.as_ref().is_some_and(|h| h.0 == w.0);
                s.want.clone().filter(|w| s.online && w.1.elapsed() < IDLE && !shown(w)).map(|w| w.0)
            };
            let now = Instant::now();
            let Some(want) = want else {
                // Paused, maybe: the clock has stopped.
                clock = None;
                clock_at = now;
                drop(s);
                std::thread::sleep(LOOK_EVERY);
                continue;
            };
            if want != song.0 {
                song = (want, now);
                (clock, clock_at, ask_at) = (None, now, now + SETTLE);
            }
            let lines = known.get(&song.0);
            let idle = matches!(lines, Some(None));
            if !idle && now >= clock_at && now >= song.1 + SETTLE / 3 {
                clock_at = now + CLOCK_EVERY;
                // The player may be a song further already.
                let got = crate::media::clock().filter(|(t, _)| song_key(&t.artist, &t.title) == song.0);
                let read = Instant::now();
                clock = got.as_ref().map(|(_, pos)| match clock {
                    // Small differences are the clock's, not the song's.
                    Some((then, p)) if (p + (read - then).as_secs_f64() - pos).abs() < 0.3 => (then, p),
                    _ => (read, *pos),
                });
                if let (None, Some((track, _)), true) = (lines, got, now >= ask_at) {
                    match lyricsdb::find(&track) {
                        Ok(found) => {
                            tracing::info!("lyrics: {}", found.as_ref().map_or("none online for this song".into(), |l| format!("{} lines found online", l.len())));
                            if known.len() >= KEEP {
                                known.clear();
                            }
                            known.insert(song.0.clone(), found);
                        }
                        Err(e) => {
                            tracing::warn!("lyrics: {e:#}");
                            ask_at = Instant::now() + RETRY;
                        }
                    }
                }
            }
            let line = match (known.get(&song.0), clock) {
                (Some(Some(l)), Some((then, pos))) => at(l, pos + then.elapsed().as_secs_f64()),
                _ => None,
            };
            lock(&s).found = line.map(|l| (song.0.clone(), l));
            drop(s);
            std::thread::sleep(LOOK_EVERY);
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::Weak;
    use windows::core::{Result, BSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BSTR};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};

    /// Apple Music's name for the pane with lyrics in time with the song.
    const PANE: &str = "TimeBasedLyrics";
    const LOOK_EVERY: Duration = Duration::from_millis(120);
    /// Between searches for the pane (it isn't open, or there are none).
    const SEARCH_EVERY: Duration = Duration::from_secs(3);

    /// Apple Music fills the pane in steps when a song starts (36 of 79
    /// lines at first): read it again this long after opening it.
    const AGAIN: [Duration; 3] = [Duration::from_millis(700), Duration::from_secs(2), Duration::from_secs(6)];

    /// The open pane and its lines.
    struct Pane {
        pane: IUIAutomationElement,
        scroll: IUIAutomationScrollPattern,
        lines: Vec<(IUIAutomationElement, String)>,
        px: f32,
    }

    pub fn run(shared: &Weak<Mutex<Shared>>) {
        // SAFETY: COM for this thread only; it lives as long as the thread.
        let uia: IUIAutomation = match unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        } {
            Ok(u) => u,
            Err(e) => return tracing::warn!("lyrics: no UI Automation: {e}"),
        };
        let t0 = Instant::now();
        let mut song = String::new();
        let mut open: Option<Pane> = None;
        let mut follow = Follow::default();
        let mut search_at = Instant::now();
        let (mut opened, mut again) = (Instant::now(), 0);
        // Exits once the worker (the only strong owner) is dropped.
        while let Some(s) = shared.upgrade() {
            let want = lock(&s).want.clone().filter(|w| w.1.elapsed() < IDLE).map(|w| w.0);
            if let Some(want) = want {
                if want != song {
                    song = want;
                    (open, follow) = (None, Follow::default());
                    search_at = Instant::now();
                }
                if open.is_none() && Instant::now() >= search_at {
                    search_at = Instant::now() + SEARCH_EVERY;
                    open = find(&uia);
                    (opened, again) = (Instant::now(), 0);
                    if let Some(p) = &open {
                        tracing::info!("lyrics: reading {} lines from Apple Music", p.lines.len());
                    }
                }
                if open.is_some() && AGAIN.get(again).is_some_and(|t| opened.elapsed() >= *t) {
                    again += 1;
                    open = find(&uia);
                }
                let now = open.as_ref().map(|p| p.look(&mut follow, t0.elapsed().as_secs_f64()));
                let found = match now {
                    Some(Ok(l)) => l,
                    // The pane closed, or shows another song.
                    Some(Err(_)) => {
                        (open, follow) = (None, Follow::default());
                        search_at = Instant::now() + LOOK_EVERY;
                        None
                    }
                    None => None,
                };
                lock(&s).have = found.map(|l| (song.clone(), l));
            } else {
                open = None;
            }
            drop(s);
            std::thread::sleep(LOOK_EVERY);
        }
    }

    impl Pane {
        fn look(&self, follow: &mut Follow, now: f64) -> Result<Option<Lyrics>> {
            // SAFETY: calls on live COM objects of this thread.
            unsafe {
                let top = self.pane.CurrentBoundingRectangle()?.top;
                let at_end = !self.scroll.CurrentVerticallyScrollable()?.as_bool() || self.scroll.CurrentVerticalScrollPercent()? >= 99.5;
                // Around the last line first: each costs a round trip.
                let from = follow.line.unwrap_or(0).saturating_sub(2);
                let mut seen = self.tops(from, from + 8, top)?;
                let all_below = seen.first().is_some_and(|l| l.1 > SUNG_AT + ARRIVING && l.0 > 0);
                let all_above = seen.last().is_some_and(|l| l.1 <= SUNG_AT + ARRIVING);
                if seen.is_empty() || all_below || all_above {
                    seen = self.tops(0, self.lines.len(), top)?;
                }
                let Some((i, sure)) = follow.look(now, &seen, at_end) else { return Ok(None) };
                // The pane may reuse its lines for the next song.
                if self.lines.get(i).is_some_and(|(e, words)| e.CurrentName().map_or(true, |n| tidy(&n.to_string()) != *words)) {
                    return Err(windows::core::Error::from(windows::Win32::Foundation::E_CHANGED_STATE));
                }
                let text = |i: usize| self.lines.get(i).map(|l| l.1.clone()).unwrap_or_default();
                Ok(Some(Lyrics {
                    prev: if i > 0 { text(i - 1) } else { String::new() },
                    now: text(i),
                    next: text(i + 1),
                    after: text(i + 2),
                    index: i,
                    sure,
                    into: (now - follow.since) as f32,
                    lasts: follow.lasts(|l| self.lines.get(l).map_or(0, |l| l.1.chars().count())),
                }))
            }
        }

        /// Tops of the lines `from..to` that are on screen.
        unsafe fn tops(&self, from: usize, to: usize, top: i32) -> Result<Vec<(usize, f32)>> {
            let mut out = Vec::new();
            for (i, (line, _)) in self.lines.iter().enumerate().take(to).skip(from) {
                let r: RECT = line.CurrentBoundingRectangle()?;
                // Lines scrolled away have no size.
                if r.bottom > r.top && r.right > r.left {
                    out.push((i, (r.top - top) as f32 / self.px));
                }
            }
            Ok(out)
        }
    }

    /// One line of words, whatever the white space.
    fn tidy(words: &str) -> String {
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn find(uia: &IUIAutomation) -> Option<Pane> {
        windows_of("applemusic.exe").into_iter().find_map(|w| read(uia, w).ok()).filter(|p| !p.lines.is_empty())
    }

    fn read(uia: &IUIAutomation, window: HWND) -> Result<Pane> {
        // SAFETY: calls on live COM objects; the VARIANT owns its string.
        unsafe {
            let id = VARIANT {
                Anonymous: VARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                        vt: VT_BSTR,
                        Anonymous: VARIANT_0_0_0 { bstrVal: std::mem::ManuallyDrop::new(BSTR::from(PANE)) },
                        ..Default::default()
                    }),
                },
            };
            let cond = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, id)?;
            let pane = uia.ElementFromHandle(window)?.FindFirst(TreeScope_Descendants, &cond)?;
            let scroll = pane.GetCurrentPatternAs(UIA_ScrollPatternId)?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            // The lines are buttons (click one to jump there); the credits
            // below them aren't.
            let found = pane.FindAllBuildCache(TreeScope_Children, &uia.CreateTrueCondition()?, &cache)?;
            let mut lines = Vec::new();
            for i in 0..found.Length()? {
                let e = found.GetElement(i)?;
                if e.CurrentControlType()? == UIA_ButtonControlTypeId {
                    let words = tidy(&e.CachedName()?.to_string());
                    lines.push((e, words));
                }
            }
            Ok(Pane { pane, scroll, lines, px: (GetDpiForWindow(window) as f32 / 96.0).max(0.5) })
        }
    }

    /// Visible top-level windows of the program `exe` (lower case).
    fn windows_of(exe: &str) -> Vec<HWND> {
        unsafe extern "system" fn add(w: HWND, out: LPARAM) -> BOOL {
            if IsWindowVisible(w).as_bool() {
                (*(out.0 as *mut Vec<HWND>)).push(w);
            }
            true.into()
        }
        let mut all: Vec<HWND> = Vec::new();
        // SAFETY: the callback only runs during the call, on our Vec.
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        all.retain(|w| program(*w).is_some_and(|p| p.rsplit('\\').next() == Some(exe)));
        all
    }

    fn program(w: HWND) -> Option<String> {
        // SAFETY: plain calls on locals; the handle is closed.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(w, Some(&mut pid));
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let (mut buf, mut len) = ([0u16; 1024], 1024u32);
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(h);
            ok.ok()?;
            Some(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_at_the_sung_spot_is_it() {
        let mut f = Follow::default();
        // As measured in Apple Music (2027-01-01): the intro, a scroll
        // caught halfway, and settled.
        assert_eq!(f.look(0.0, &[(0, 60.0), (1, 121.0), (2, 182.0)], false), Some((0, true)));
        assert_eq!(f.look(0.3, &[(0, 30.0), (1, 76.0), (2, 136.0)], false), Some((1, true)));
        assert_eq!(f.look(0.6, &[(1, 60.0), (2, 121.0)], false), Some((1, true)));
        // You jump back in the song.
        assert_eq!(f.look(0.9, &[(0, 60.0), (1, 121.0)], false), Some((0, true)));
        assert_eq!(f.look(1.2, &[], false), None, "minimized: no positions");
    }

    #[test]
    fn at_the_end_it_goes_on_at_the_songs_pace() {
        let mut f = Follow::default();
        let mut t = 0.0;
        for i in 0..6 {
            f.look(t, &[(i, 60.0), (i + 1, 121.0)], false);
            t += 1.0;
            f.look(t, &[(i, 60.0), (i + 1, 121.0)], false);
            t += 1.0;
        }
        // The pane stops scrolling with lines 5 to 8 in it.
        let end = [(5, 60.0), (6, 121.0), (7, 182.0), (8, 243.0)];
        let got: Vec<_> = (0..10).map(|i| f.look(t + f64::from(i), &end, true).unwrap()).collect();
        assert!(got.iter().all(|g| !g.1), "a guess says so");
        assert!(got.windows(2).all(|w| w[1].0 == w[0].0 || w[1].0 == w[0].0 + 1), "{got:?}");
        assert_eq!(got.last().unwrap().0, 8, "and stops at the last line");
    }

    #[test]
    fn timed_lines_follow_the_songs_clock() {
        let l: Vec<(f64, String)> = [(0.0, ""), (10.0, "one"), (12.0, "two"), (60.0, "three")].map(|(t, w)| (t, w.to_string())).into();
        let now = |p: f64| at(&l, p).map(|l| (l.index, l.now, l.next));
        assert_eq!(now(5.0), Some((0, "".into(), "one".into())), "the intro");
        assert_eq!(now(10.0), Some((1, "one".into(), "two".into())));
        assert_eq!(now(200.0), Some((3, "three".into(), "".into())));
        assert_eq!(now(-1.0), None);
        let one = at(&l, 11.0).unwrap();
        assert!((one.into - 1.0).abs() < 1e-5 && one.lasts < 2.0);
        assert!(at(&l, 13.0).unwrap().lasts < 3.0, "a solo after it isn't part of the line");
    }

    #[test]
    fn a_line_lasts_by_its_length_and_the_songs_speed() {
        let mut f = Follow::default();
        let letters = |l: usize| if l == 3 { 40 } else { 20 };
        f.look(0.0, &[(0, 60.0)], false);
        let before = f.lasts(letters);
        assert!((1.0..2.0).contains(&before), "nothing learned: an ordinary speed, {before}");
        // Two seconds for every 20 letters: 40 take four, a bit less shown.
        for i in 1..4 {
            f.look(f64::from(i as u32) * 2.0, &[(i, 60.0)], false);
        }
        assert!((f.lasts(letters) - 3.6).abs() < 0.01, "{}", f.lasts(letters));
    }

    #[test]
    fn a_pause_isnt_counted_as_singing() {
        let mut f = Follow::default();
        f.look(0.0, &[(0, 60.0)], false);
        f.look(1.5, &[(1, 60.0)], false);
        let end = [(1, 60.0), (2, 121.0)];
        assert_eq!(f.look(60.0, &end, true), Some((1, false)));
    }

    /// Against a playing Apple Music with its lyrics open (positions only):
    /// `cargo test -p rsoverlay-ui -- --ignored live_lyrics --nocapture`.
    #[test]
    #[ignore]
    fn live_lyrics_are_followed() {
        let w = LyricsWorker::spawn();
        let (t0, mut last, mut changes) = (Instant::now(), None, 0);
        while t0.elapsed() < Duration::from_secs(25) {
            let l = w.latest("live", false).map(|l| (l.index, l.sure, l.now.len(), l.next.len()));
            if l != last {
                println!("{:5.1} s: line {l:?}", t0.elapsed().as_secs_f32());
                changes += 1;
                last = l;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(changes > 1, "a line was found");
    }

    /// Whatever plays now, looked up online (positions only):
    /// `cargo test -p rsoverlay-ui -- --ignored live_online --nocapture`.
    #[test]
    #[ignore]
    fn live_online_lyrics_are_followed() {
        let (t, pos) = crate::media::clock().expect("something plays and tells its position");
        println!("{} plays, {pos:.1} of {:.0} s", t.source, t.length);
        let song = song_key(&t.artist, &t.title);
        let w = LyricsWorker::spawn();
        let (t0, mut last, mut changes) = (Instant::now(), None, 0);
        while t0.elapsed() < Duration::from_secs(25) {
            let _ = w.latest(&song, true);
            // Only the database's, also where the player shows its own.
            lock(&w.shared).have = None;
            let l = lock(&w.shared).found.clone().map(|(_, l)| (l.index, l.now.len(), (l.lasts * 10.0) as i32));
            if l != last {
                println!("{:5.1} s: line {l:?}", t0.elapsed().as_secs_f32());
                changes += 1;
                last = l;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(changes > 1, "a line was found");
    }
}
