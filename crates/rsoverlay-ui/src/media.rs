//! System media control — titles of whatever is playing + play/pause
//! / next / prev writes — via Windows
//! `GlobalSystemMediaTransportControlsSession` (SMTC). Non-Windows
//! stubs out.

#[derive(Clone, Debug, Default)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub playing: bool,
}

/// Polls SMTC on its own thread. The WinRT calls block until the
/// system media service answers, and that service can stall: polling
/// on the UI thread would freeze the whole overlay with it.
pub struct MediaWorker {
    shared: std::sync::Arc<WorkerShared>,
}

#[derive(Default)]
struct WorkerShared {
    /// Latest track + album-art look (art only while `want_art`).
    latest: std::sync::Mutex<(Option<MediaInfo>, Option<ArtLook>)>,
    want_art: std::sync::atomic::AtomicBool,
}

/// One cover lookup in the log: which song, what came back, which try.
fn log_art(key: &str, art: Option<&ArtLook>, attempt: u32) {
    match art {
        Some(a) => tracing::info!("media: cover for {key:?}: {}x{} (try {attempt})", a.cover.size[0], a.cover.size[1]),
        None => tracing::info!("media: no cover yet for {key:?} (try {attempt})"),
    }
}

/// Ask the player for the cover again, `polls` (0.5 s each) into a song?
/// Players (Apple Music) publish the title before the cover: at first
/// there is none, or a stand-in (the playlist's picture, the last song's
/// cover), sometimes for long. None yet: every 2 s for as long as it
/// takes (a one-minute cap still left songs coverless, owner). Got one:
/// every 2 s for the first 30 s, then every 10 s, in case it was a
/// stand-in (owner: no album cover on the wrist).
fn art_due(polls: u32, have: bool) -> bool {
    polls.is_multiple_of(if have && polls > 60 { 20 } else { 4 })
}

/// Is `new` a different picture? A failed lookup never drops the one we
/// have, and the same picture isn't uploaded again.
fn art_changed(old: Option<&ArtLook>, new: Option<&ArtLook>) -> bool {
    match (old, new) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(o), Some(n)) => o.cover != n.cover,
    }
}

/// How long the current song has played, counted here for players that
/// don't say (Firefox). Jumps inside a song can't be seen.
struct PlayCount {
    song: Option<(String, String, String)>,
    /// Seconds before the last pause.
    before: f64,
    since: Option<std::time::Instant>,
    /// False for a song that was on already when we came, with nothing to
    /// tell since when.
    sure: bool,
}

static COUNTED: std::sync::Mutex<PlayCount> = std::sync::Mutex::new(PlayCount::new());

impl PlayCount {
    const fn new() -> Self {
        Self { song: None, before: 0.0, since: None, sure: false }
    }

    /// `said_ago`: seconds since the player last told the system anything,
    /// which it does when a song starts.
    fn see(&mut self, m: Option<&MediaInfo>, now: std::time::Instant, said_ago: impl Fn() -> Option<f64>) {
        let song = m.map(|m| (m.source.clone(), m.artist.clone(), m.title.clone()));
        if song != self.song {
            // The same player's next song starts now. Another player's (or
            // the first we see) may have been on for a while.
            let same_player = matches!((&song, &self.song), (Some(a), Some(b)) if a.0 == b.0);
            let on = if same_player { Some(0.0) } else { m.filter(|m| m.playing).and_then(|_| said_ago()).filter(|s| (0.0..1200.0).contains(s)) };
            (self.song, self.before, self.since, self.sure) = (song, on.unwrap_or(0.0), None, on.is_some());
        }
        match (m.is_some_and(|m| m.playing), self.since) {
            (true, None) => self.since = Some(now),
            (false, Some(s)) => {
                self.before += (now - s).as_secs_f64();
                self.since = None;
                // The title comes before the song is loaded.
                if self.before < 1.5 {
                    self.before = 0.0;
                }
            }
            _ => {}
        }
    }

    fn at(&self, source: &str, artist: &str, title: &str, now: std::time::Instant) -> Option<f64> {
        let (s, a, t) = self.song.as_ref()?;
        (self.sure && s == source && a == artist && t == title).then(|| self.before + self.since.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64()))
    }
}

/// The current song and how far it is (s) right now, for lyrics in time
/// with it: as its player says, else as counted here.
pub fn clock() -> Option<(rsoverlay_core::lyricsdb::Track, f64)> {
    let (track, says) = player_clock()?;
    let pos = match says {
        Some(p) => p,
        None => COUNTED.lock().ok()?.at(&track.source, &track.artist, &track.title, std::time::Instant::now())?,
    };
    Some((track, pos))
}

impl MediaWorker {
    pub fn spawn() -> Self {
        let shared = std::sync::Arc::new(WorkerShared::default());
        let weak = std::sync::Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().name("rso-media".into()).spawn(move || {
            let mut art_for = String::new();
            let mut art = None;
            let mut art_retry = 0u32;
            // Logged so a pause we didn't ask for can be lined up with
            // what the overlay was doing (tester: music paused / resumed
            // as the overlay opened / closed).
            let mut was_playing: Option<bool> = None;
            // Exits once the worker (the only strong owner) is dropped.
            while let Some(s) = weak.upgrade() {
                let info = poll();
                let playing = info.as_ref().map(|m| m.playing);
                if playing != was_playing && was_playing.is_some() {
                    let src = info.as_ref().map(|m| m.source.as_str()).unwrap_or("-");
                    tracing::info!("media: {} -> {} ({src})", state_name(was_playing), state_name(playing));
                }
                was_playing = playing;
                if let Ok(mut c) = COUNTED.lock() {
                    c.see(info.as_ref(), std::time::Instant::now(), said_ago);
                }
                let want = s.want_art.load(std::sync::atomic::Ordering::Relaxed);
                // Keyed by player + title: two players with one title (or a
                // switch back to the first) must not share a miss.
                let key = info.as_ref().filter(|m| !m.title.is_empty()).map(|m| format!("{} | {}", m.source, m.title)).unwrap_or_default();
                if !want {
                    art_for.clear();
                    art = None;
                } else if key != art_for {
                    art_for = key;
                    art_retry = 0;
                    art = if art_for.is_empty() { None } else { art_look() };
                    log_art(&art_for, art.as_ref(), 0);
                } else if !art_for.is_empty() {
                    art_retry += 1;
                    if art_due(art_retry, art.is_some()) {
                        let new = art_look();
                        let changed = art_changed(art.as_ref(), new.as_ref());
                        if changed || (art.is_none() && (art_retry == 4 || art_retry.is_multiple_of(120))) {
                            log_art(&art_for, new.as_ref(), art_retry / 4);
                        }
                        if changed {
                            art = new;
                        }
                    }
                }
                if let Ok(mut l) = s.latest.lock() {
                    *l = (info, art.clone());
                }
                drop(s);
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        Self { shared }
    }

    /// Latest result; never blocks on the media service.
    pub fn latest(&self, want_art: bool) -> (Option<MediaInfo>, Option<ArtLook>) {
        self.shared.want_art.store(want_art, std::sync::atomic::Ordering::Relaxed);
        self.shared.latest.lock().map(|l| l.clone()).unwrap_or_default()
    }
}

/// What the Media theme takes from the album art: an accent colour and
/// the cover itself (shown behind the clock + media on the wrist).
#[derive(Clone, Debug)]
pub struct ArtLook {
    pub accent: Option<egui::Color32>,
    pub cover: std::sync::Arc<egui::ColorImage>,
}

/// Longest edge of the cover kept for the wrist (it's shown ~300 pt
/// wide; full-size art is 800+ px).
pub const COVER_EDGE: usize = 320;

/// Cover pixels (`w` x `h`, BGRA / RGBA) -> RGBA image, area-averaged
/// down so the longest edge is at most `max`. Pure.
pub fn cover_image(px: &[u8], w: usize, h: usize, bgra: bool, max: usize) -> Option<egui::ColorImage> {
    if w == 0 || h == 0 || px.len() < w * h * 4 || max == 0 {
        return None;
    }
    let k = (w.max(h)).div_ceil(max).max(1);
    let (ow, oh) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = Vec::with_capacity(ow * oh * 4);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut acc = [0u32; 3];
            let mut n = 0u32;
            for y in oy * k..((oy + 1) * k).min(h) {
                for x in ox * k..((ox + 1) * k).min(w) {
                    let p = &px[(y * w + x) * 4..][..4];
                    let (r, g, b) = if bgra { (p[2], p[1], p[0]) } else { (p[0], p[1], p[2]) };
                    acc[0] += u32::from(r);
                    acc[1] += u32::from(g);
                    acc[2] += u32::from(b);
                    n += 1;
                }
            }
            let n = n.max(1);
            out.extend_from_slice(&[(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, 255]);
        }
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([ow, oh], &out))
}

/// A made-up "Northern Lights" cover (aurora bands over a night sky)
/// for previews and screenshots: nobody's real album art.
pub fn demo_cover() -> egui::ColorImage {
    const N: usize = 256;
    let mut px = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            // Night sky: deep blue at the top to near-black at the bottom.
            let sky = [0.04 + 0.05 * (1.0 - v), 0.06 + 0.08 * (1.0 - v), 0.16 + 0.18 * (1.0 - v)];
            // Two wavy aurora curtains, green fading to violet upward.
            let mut glow = [0.0_f32; 3];
            for (k, (amp, base, col)) in [(0.08, 0.42, [0.20, 0.95, 0.62]), (0.06, 0.30, [0.55, 0.40, 0.95])].iter().enumerate() {
                let line = base + amp * (u * 6.3 + k as f32 * 1.7).sin() + 0.03 * (u * 17.0).sin();
                let d = v - line;
                let a = if d > 0.0 { (-(d / 0.035).powi(2)).exp() } else { (-(d / 0.16).powi(2)).exp() * 0.8 };
                for c in 0..3 {
                    glow[c] += col[c] * a;
                }
            }
            // Dark hills along the bottom.
            let hill = 0.80 + 0.05 * (u * 4.0).sin() + 0.03 * (u * 11.0 + 1.0).sin();
            let land = if v > hill { 0.15 } else { 1.0 };
            for c in 0..3 {
                px.push(((sky[c] + glow[c]).min(1.0) * land * 255.0) as u8);
            }
            px.push(255);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([N, N], &px)
}

#[derive(Copy, Clone, Debug)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
}

fn state_name(p: Option<bool>) -> &'static str {
    match p {
        Some(true) => "playing",
        Some(false) => "paused",
        None => "no session",
    }
}

#[cfg(windows)]
pub fn poll() -> Option<MediaInfo> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

    let mgr = Mgr::RequestAsync().ok()?.get().ok()?;
    let session = mgr.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let playback = session.GetPlaybackInfo().ok()?;
    let status = playback.PlaybackStatus().ok()?;
    let title = props.Title().ok()?.to_string();
    let artist = props.Artist().ok()?.to_string();
    let source = session.SourceAppUserModelId().ok()?.to_string();
    Some(MediaInfo {
        title,
        artist,
        source,
        playing: status == Status::Playing,
    })
}

/// Seconds since the current player last told Windows its position.
#[cfg(windows)]
fn said_ago() -> Option<f64> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    let t = Mgr::RequestAsync().ok()?.get().ok()?.GetCurrentSession().ok()?.GetTimelineProperties().ok()?;
    let said = t.LastUpdatedTime().ok()?.UniversalTime as f64 / 1e7 - 11_644_473_600.0;
    Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() - said)
}

#[cfg(not(windows))]
fn said_ago() -> Option<f64> {
    None
}

/// The current song and how far its player says it is (s).
#[cfg(windows)]
fn player_clock() -> Option<(rsoverlay_core::lyricsdb::Track, Option<f64>)> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    const TICKS: f64 = 1e7;
    let session = Mgr::RequestAsync().ok()?.get().ok()?.GetCurrentSession().ok()?;
    let t = session.GetTimelineProperties().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let rate = session.GetPlaybackInfo().and_then(|p| p.PlaybackRate()).and_then(|r| r.Value()).ok().filter(|r| *r > 0.0).unwrap_or(1.0);
    let track = rsoverlay_core::lyricsdb::Track {
        title: props.Title().ok()?.to_string(),
        artist: props.Artist().ok()?.to_string(),
        album: props.AlbumTitle().map(|a| a.to_string()).unwrap_or_default(),
        source: session.SourceAppUserModelId().ok()?.to_string(),
        length: (t.EndTime().ok()?.Duration - t.StartTime().ok()?.Duration) as f64 / TICKS,
        cover: None,
    };
    if track.length <= 0.0 {
        return Some((track, None));
    }
    // The position is from when the player last said so (100 ns since 1601).
    let said = t.LastUpdatedTime().ok()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
    let pos = t.Position().ok()?.Duration as f64 / TICKS + (now - said).max(0.0) * rate;
    (pos <= track.length + 5.0).then_some((track, Some(pos)))
}

#[cfg(target_os = "linux")]
fn player_clock() -> Option<(rsoverlay_core::lyricsdb::Track, Option<f64>)> {
    crate::mpris::clock().map(|(t, pos)| {
        let says = (t.length > 0.0).then_some(pos);
        (t, says)
    })
}

/// The current song's cover size.
#[cfg(windows)]
pub fn cover_size() -> Option<(usize, usize)> {
    art_pixels().map(|(_, w, h, _)| (w, h))
}

#[cfg(target_os = "linux")]
pub use crate::mpris::cover_size;

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn cover_size() -> Option<(usize, usize)> {
    None
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn player_clock() -> Option<(rsoverlay_core::lyricsdb::Track, Option<f64>)> {
    None
}

/// [`send_now`], but never from a test: one clicks all over the wrist and
/// skipped through the owner's music each time it ran.
pub fn send(cmd: MediaCommand) -> bool {
    #[cfg(test)]
    tests::SENT.with(|n| n.set(n.get() + 1));
    cfg!(test) || send_now(cmd)
}

/// Fire a transport command at whatever media app currently owns the
/// SMTC session (Spotify, browser tab, local player, whatever). The
/// toggle semantics for play/pause match what the media keys on your
/// keyboard already do — if nothing is playing and nothing is paused,
/// the command silently fails rather than guessing.
#[cfg(windows)]
fn send_now(cmd: MediaCommand) -> bool {
    tracing::info!("media: sending {cmd:?}");
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;

    let Some(mgr) = Mgr::RequestAsync().ok().and_then(|op| op.get().ok()) else {
        return false;
    };
    let Ok(session) = mgr.GetCurrentSession() else {
        return false;
    };
    let result = match cmd {
        MediaCommand::PlayPause => {
            let status = session
                .GetPlaybackInfo()
                .and_then(|p| p.PlaybackStatus())
                .ok();
            match status {
                Some(Status::Playing) => {
                    session.TryPauseAsync().ok().and_then(|op| op.get().ok())
                }
                _ => session.TryPlayAsync().ok().and_then(|op| op.get().ok()),
            }
        }
        MediaCommand::Next => session
            .TrySkipNextAsync()
            .ok()
            .and_then(|op| op.get().ok()),
        MediaCommand::Previous => session
            .TrySkipPreviousAsync()
            .ok()
            .and_then(|op| op.get().ok()),
    };
    result.unwrap_or(false)
}

#[cfg(target_os = "linux")]
pub use crate::mpris::poll;
#[cfg(target_os = "linux")]
use crate::mpris::send as send_now;

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn poll() -> Option<MediaInfo> {
    None
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn send_now(_cmd: MediaCommand) -> bool {
    false
}

/// Media theme accent for a cover without colour (greyscale art).
pub const NEUTRAL_ACCENT: egui::Color32 = egui::Color32::from_rgb(0xE6, 0xE6, 0xE6);

/// Most vivid colour of an image (BGRA or RGBA bytes), as an accent on
/// true black. Pure. Hues are binned and scored by how much of the image
/// is strongly coloured (saturation² × value, so a big vivid patch beats
/// a large dull one); the colour is then taken from that hue's most
/// saturated pixels, not their average (averaging washed it out; tester:
/// "lame"), and set to a bright, saturated tone that reads on black.
/// Greys and near-blacks are ignored.
pub fn vivid_color(px: &[u8], bgra: bool) -> Option<egui::Color32> {
    struct P {
        h: f32,
        s: f32,
        v: f32,
    }
    let mut pts = Vec::new();
    let mut score = [0.0_f32; 12];
    for p in px.as_chunks::<4>().0.iter().step_by(3) {
        let (r, g, b) = if bgra { (p[2], p[1], p[0]) } else { (p[0], p[1], p[2]) };
        let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let mx = rf.max(gf).max(bf);
        let mn = rf.min(gf).min(bf);
        let s = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if s < 0.25 || mx < 0.2 || p[3] < 128 {
            continue;
        }
        let h = if mx == rf {
            ((gf - bf) / (mx - mn)).rem_euclid(6.0)
        } else if mx == gf {
            (bf - rf) / (mx - mn) + 2.0
        } else {
            (rf - gf) / (mx - mn) + 4.0
        } * 60.0;
        score[((h / 30.0) as usize).min(11)] += s * s * mx;
        pts.push(P { h, s, v: mx });
    }
    let (best, &sc) = score.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if sc <= 0.0 {
        return None;
    }
    // That hue's most saturated quarter: circular-mean hue, its saturation.
    let mut mine: Vec<&P> = pts.iter().filter(|p| ((p.h / 30.0) as usize).min(11) == best).collect();
    mine.sort_by(|a, b| (b.s * b.v).total_cmp(&(a.s * a.v)));
    let top = &mine[..mine.len().div_ceil(4)];
    let (sx, sy) = top.iter().fold((0.0_f32, 0.0_f32), |(x, y), p| (x + p.h.to_radians().cos(), y + p.h.to_radians().sin()));
    let hue = sy.atan2(sx).to_degrees().rem_euclid(360.0);
    let sat = (top.iter().map(|p| p.s).sum::<f32>() / top.len() as f32).clamp(0.55, 0.85);
    // Yellows / greens look brighter than blues at the same value: keep
    // every hue about as legible on black, never neon-white.
    let val = if (40.0..170.0).contains(&hue) { 0.88 } else { 0.97 };
    Some(hsv(hue, sat, val))
}

fn hsv(h: f32, s: f32, v: f32) -> egui::Color32 {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let u = |f: f32| ((f + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgb(u(r), u(g), u(b))
}

/// The current SMTC session's album art as pixels (bytes, w, h, is-BGRA).
#[cfg(windows)]
pub fn art_pixels() -> Option<(Vec<u8>, usize, usize, bool)> {
    use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat};
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Mgr;
    let mgr = Mgr::RequestAsync().ok()?.get().ok()?;
    let props = mgr.GetCurrentSession().ok()?.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let dec = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let fmt = dec.BitmapPixelFormat().ok()?;
    let (w, h) = (dec.PixelWidth().ok()? as usize, dec.PixelHeight().ok()? as usize);
    let data = dec.GetPixelDataAsync().ok()?.get().ok()?.DetachPixelData().ok()?.to_vec();
    match fmt {
        BitmapPixelFormat::Bgra8 => Some((data, w, h, true)),
        BitmapPixelFormat::Rgba8 => Some((data, w, h, false)),
        _ => None,
    }
}

/// Accent colour from the current SMTC session's album art.
#[cfg(windows)]
pub fn art_look() -> Option<ArtLook> {
    let (px, w, h, bgra) = art_pixels()?;
    Some(ArtLook { accent: vivid_color(&px, bgra), cover: std::sync::Arc::new(cover_image(&px, w, h, bgra, COVER_EDGE)?) })
}

#[cfg(not(windows))]
pub fn art_look() -> Option<ArtLook> {
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        /// Commands a test would have sent to the player.
        pub static SENT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn picks_the_vivid_hue_not_the_grey_background() {
        // 80 % grey background, 20 % saturated blue.
        let mut px = Vec::new();
        for i in 0..1000 {
            if i % 5 == 0 {
                px.extend_from_slice(&[30, 60, 200, 255]); // RGBA blue
            } else {
                px.extend_from_slice(&[120, 120, 120, 255]);
            }
        }
        let c = vivid_color(&px, false).unwrap();
        assert!(c.b() > c.r() && c.b() > c.g(), "{c:?}");
        // Lifted for legibility on black.
        assert!(c.b() > 200);
    }

    /// Writes what's playing's art and the old / new accent swatches to
    /// RSO_ART_DUMP (raw RGBA) to compare by eye. Needs media playing.
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn dump_current_art() {
        let (px, w, h, bgra) = art_pixels().expect("nothing with art playing");
        let c = vivid_color(&px, bgra);
        println!("accent {c:?}, art {w}x{h}");
        if let Ok(d) = std::env::var("RSO_ART_DUMP") {
            std::fs::write(format!("{d}/art_{w}x{h}_{}.raw", if bgra { "bgra" } else { "rgba" }), &px).unwrap();
        }
    }

    #[test]
    fn a_vivid_patch_is_taken_at_full_strength() {
        // Mostly dull brownish-red, a smaller saturated magenta patch.
        let mut px = Vec::new();
        for i in 0..1200 {
            if i % 4 == 0 {
                px.extend_from_slice(&[230, 30, 200, 255]);
            } else {
                px.extend_from_slice(&[120, 80, 70, 255]);
            }
        }
        let c = vivid_color(&px, false).unwrap();
        let (mx, mn) = (c.r().max(c.g()).max(c.b()), c.r().min(c.g()).min(c.b()));
        assert!(c.r() > c.g() && c.b() > c.g(), "magenta, not the dull red: {c:?}");
        assert!((mx - mn) as f32 / mx as f32 > 0.55, "saturated, not washed out: {c:?}");
    }

    #[test]
    fn cover_is_scaled_down_keeping_its_shape_and_colours() {
        // 800 x 400, left half blue, right half orange (BGRA).
        let (w, h) = (800usize, 400usize);
        let mut px = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                px.extend_from_slice(if x < w / 2 { &[200, 60, 30, 255] } else { &[40, 120, 230, 255] });
            }
        }
        let c = cover_image(&px, w, h, true, 320).unwrap();
        assert_eq!(c.size, [267, 134]);
        let at = |x: usize| c.pixels[(c.size[1] / 2) * c.size[0] + x];
        assert_eq!((at(0).r(), at(0).g(), at(0).b()), (30, 60, 200), "blue stays blue");
        assert_eq!((at(266).r(), at(266).b()), (230, 40), "orange stays orange");
        // Small art is kept as is.
        assert_eq!(cover_image(&px[..64 * 64 * 4], 64, 64, true, 320).unwrap().size, [64, 64]);
    }

    /// Apple Music gave the playlist's picture first and the song's cover
    /// later; the first one stayed on the wrist for the whole song.
    #[test]
    fn a_stand_in_cover_is_replaced_by_the_real_one() {
        let look = |edge: usize, v: u8| ArtLook { accent: None, cover: std::sync::Arc::new(egui::ColorImage::new([edge, edge], egui::Color32::from_gray(v))) };
        let (stand_in, real) = (look(30, 9), look(26, 90));
        assert!(art_changed(None, Some(&stand_in)));
        assert!(art_changed(Some(&stand_in), Some(&real)));
        assert!(art_changed(Some(&stand_in), Some(&look(30, 90))), "same size, other picture");
        assert!(!art_changed(Some(&real), Some(&look(26, 90))), "same picture: keep the texture");
        assert!(!art_changed(Some(&real), None), "a failed lookup keeps it");
        // Checked early and often, then rarely, but never given up.
        let due = |have: bool, r: std::ops::RangeInclusive<u32>| r.filter(|&p| art_due(p, have)).count();
        assert_eq!((due(true, 1..=60), due(true, 61..=180)), (15, 6));
        assert_eq!(due(false, 1..=180), 45);
    }

    #[test]
    fn songs_without_a_clock_are_counted() {
        let t0 = std::time::Instant::now();
        let at = |s: f64| t0 + std::time::Duration::from_secs_f64(s);
        let m = |title: &str, playing| MediaInfo { title: title.into(), artist: "The Example Band".into(), source: "firefox".into(), playing };
        let mut c = PlayCount::new();
        let none = || None;
        c.see(Some(&m("Zero", false)), at(0.0), none);
        let pos = |c: &PlayCount, title: &str, s: f64| c.at("firefox", "The Example Band", title, at(s)).map(|p| (p * 10.0).round() / 10.0);
        // Title first, then it loads, then it plays.
        c.see(Some(&m("One", true)), at(0.0), none);
        c.see(Some(&m("One", false)), at(0.5), none);
        c.see(Some(&m("One", true)), at(2.0), none);
        assert_eq!(pos(&c, "One", 12.0), Some(10.0));
        c.see(Some(&m("One", false)), at(12.0), none);
        assert_eq!(pos(&c, "One", 60.0), Some(10.0), "paused: it stands still");
        c.see(Some(&m("One", true)), at(60.0), none);
        assert_eq!(pos(&c, "One", 65.0), Some(15.0));
        assert_eq!(pos(&c, "Two", 65.0), None, "not that song yet");
        c.see(Some(&m("Two", true)), at(66.0), none);
        assert_eq!(pos(&c, "Two", 69.0), Some(3.0));
        c.see(None, at(70.0), none);
        assert_eq!(pos(&c, "Two", 71.0), None);
        // Another player, in the middle of its song already.
        c.see(Some(&m("Two", true)), at(80.0), || Some(42.0));
        assert_eq!(pos(&c, "Two", 81.0), Some(43.0));
        let mut c = PlayCount::new();
        c.see(Some(&m("One", true)), at(0.0), none);
        assert_eq!(pos(&c, "One", 5.0), None, "on already, nobody knows since when");
        c.see(Some(&m("Two", true)), at(9.0), || Some(200.0));
        assert_eq!(pos(&c, "Two", 10.0), Some(1.0), "its next song starts now");
    }

    #[test]
    fn all_grey_gives_none() {
        let px = [100u8, 100, 100, 255].repeat(500);
        assert_eq!(vivid_color(&px, true), None);
    }
}
