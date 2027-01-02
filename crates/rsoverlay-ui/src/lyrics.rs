//! Lyrics of the playing song, in time with it, for any player on Windows
//! and Linux: they come from an open database
//! ([`rsoverlay_core::lyricsdb`]) and the system says how far the song is
//! ([`crate::media::clock`]). Only if the user turned it on.
//!
//! Never read them from a player's window: searching Apple Music's through
//! UI Automation got stuck inside it and froze it for good (2027-01-01).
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
    /// Seconds into this line already, and how long it about takes.
    pub into: f32,
    pub lasts: f32,
}

/// Stop following the player this long after nobody asked.
const IDLE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Shared {
    /// The song to follow, and when it was last asked for.
    want: Option<(String, Instant)>,
    /// The song the lyrics are of, and the lyrics.
    found: Option<(String, Lyrics)>,
}

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Works on its own thread: players and the database can take their time.
pub struct LyricsWorker {
    shared: Arc<Mutex<Shared>>,
}

impl LyricsWorker {
    pub fn spawn() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().name("rso-lyrics".into()).spawn(move || web::run(&weak));
        Self { shared }
    }

    /// The lyrics of `song` (see [`song_key`]) right now. Call it while
    /// they're on screen and allowed: nothing is asked otherwise.
    pub fn latest(&self, song: &str) -> Option<Lyrics> {
        let mut s = lock(&self.shared);
        s.want = Some((song.to_owned(), Instant::now()));
        s.found.as_ref().filter(|(of, _)| of == song).map(|(_, l)| l.clone())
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
        into: (pos - lines[i].0) as f32,
        lasts: (lasts * 0.95).max(0.3) as f32,
    })
}

/// The song's clock: expected at `due` s, the player says `says`. Players
/// round (Apple Music by half a second and more), so small differences only
/// pull it along; a big one is a jump in the song. Pure.
fn settle(due: f64, says: f64) -> f64 {
    if (says - due).abs() < 1.2 {
        due + (says - due) * 0.15
    } else {
        says
    }
}

/// `pos`, but not a hair before the line `shown`, so it doesn't flick back
/// to the one before. Pure.
fn hold(lines: &[(f64, String)], pos: f64, shown: Option<usize>) -> f64 {
    shown.and_then(|i| lines.get(i)).map_or(pos, |l| if pos < l.0 && l.0 - pos < 0.5 { l.0 } else { pos })
}

/// Lyrics from the database, in time by the player's clock.
mod web {
    use super::*;
    use rsoverlay_core::lyricsdb::{self, Timed};
    use std::collections::HashMap;
    use std::sync::Weak;

    const LOOK_EVERY: Duration = Duration::from_millis(100);
    /// Between questions to the player where it is.
    const CLOCK_EVERY: Duration = Duration::from_secs(1);
    /// A song has to play this long first: skipping through a list must not
    /// ask for every one.
    const SETTLE: Duration = Duration::from_millis(1500);
    /// After the database didn't answer.
    const RETRY: Duration = Duration::from_secs(60);
    /// How long a cover may take to show up.
    const COVER_WAIT: Duration = Duration::from_secs(12);
    /// Songs remembered.
    const KEEP: usize = 64;

    pub fn run(shared: &Weak<Mutex<Shared>>) {
        let mut known: HashMap<String, Option<Timed>> = HashMap::new();
        let mut song = (String::new(), Instant::now());
        let mut clock: Option<(Instant, f64)> = None;
        let mut shown = None;
        let (mut clock_at, mut ask_at) = (Instant::now(), Instant::now());
        // Exits once the worker (the only strong owner) is dropped.
        while let Some(s) = shared.upgrade() {
            let want = lock(&s).want.clone().filter(|w| w.1.elapsed() < IDLE).map(|w| w.0);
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
                (clock, shown, clock_at, ask_at) = (None, None, now, now + SETTLE);
            }
            let lines = known.get(&song.0);
            let idle = matches!(lines, Some(None));
            if !idle && now >= clock_at && now >= song.1 + SETTLE / 3 {
                clock_at = now + CLOCK_EVERY;
                // The player may be a song further already.
                let got = crate::media::clock().filter(|(t, _)| song_key(&t.artist, &t.title) == song.0);
                let read = Instant::now();
                clock = got.as_ref().map(|(_, pos)| match clock {
                    Some((then, p)) => (read, settle(p + (read - then).as_secs_f64(), *pos)),
                    None => (read, *pos),
                });
                if let (None, Some((mut track, _)), true) = (lines, got, now >= ask_at) {
                    if track.needs_cover() {
                        track.cover = crate::media::cover_size();
                        // The cover comes later than the title.
                        if !track.worth_asking() && song.1.elapsed() < COVER_WAIT {
                            ask_at = now + COVER_WAIT / 6;
                            continue;
                        }
                    }
                    if !track.worth_asking() {
                        tracing::info!("lyrics: not looked up, this may be a video");
                        known.insert(song.0.clone(), None);
                        continue;
                    }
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
                (Some(Some(l)), Some((then, pos))) => at(l, hold(l, pos + then.elapsed().as_secs_f64(), shown)),
                _ => None,
            };
            shown = line.as_ref().map(|l| l.index);
            lock(&s).found = line.map(|l| (song.0.clone(), l));
            drop(s);
            std::thread::sleep(LOOK_EVERY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_coarse_clock_doesnt_flick_lines_back() {
        let l: Vec<(f64, String)> = [(0.0, ""), (10.0, "one"), (12.0, "two")].map(|(t, w)| (t, w.to_string())).into();
        assert_eq!(hold(&l, 9.8, Some(1)), 10.0, "a hair early: it stays");
        assert_eq!(hold(&l, 9.0, Some(1)), 9.0, "really moved back");
        assert_eq!(hold(&l, 9.8, None), 9.8);
        // A player that only tells whole seconds: no line ever goes back.
        let (mut due, mut shown, mut seen) = (8.0_f64, None, Vec::new());
        for i in 0..60 {
            let real = 8.0 + f64::from(i) * 0.1;
            due += if i == 0 { 0.0 } else { 0.1 };
            if i % 10 == 3 {
                due = settle(due, real.floor());
            }
            shown = at(&l, hold(&l, due, shown)).map(|l| l.index);
            seen.push(shown);
        }
        assert!(seen.windows(2).all(|w| w[1] >= w[0]), "{seen:?}");
        assert_eq!(seen.last(), Some(&Some(2)));
        assert_eq!(settle(100.0, 30.0), 30.0, "you moved in the song");
    }

    /// Whatever plays now, looked up online (positions only):
    /// `cargo test -p rsoverlay-ui -- --ignored live_online --nocapture`.
    #[test]
    #[ignore]
    fn live_online_lyrics_are_followed() {
        let _counts = crate::media::MediaWorker::spawn();
        std::thread::sleep(Duration::from_secs(1));
        let (t, pos) = crate::media::clock().expect("something plays and tells its position");
        println!("{} plays, {pos:.1} of {:.0} s", t.source, t.length);
        let mut song = song_key(&t.artist, &t.title);
        let w = LyricsWorker::spawn();
        let secs = Duration::from_secs(std::env::var("RSO_LIVE_S").ok().and_then(|s| s.parse().ok()).unwrap_or(25));
        let (t0, mut last, mut changes) = (Instant::now(), None, 0);
        while t0.elapsed() < secs {
            if t0.elapsed().as_millis() % 2000 < 60 {
                if let Some((t, _)) = crate::media::clock() {
                    song = song_key(&t.artist, &t.title);
                }
            }
            let l = w.latest(&song).map(|l| (l.index, l.now.len(), (l.lasts * 10.0) as i32));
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
