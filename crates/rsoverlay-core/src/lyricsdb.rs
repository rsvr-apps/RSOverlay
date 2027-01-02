//! Lyrics in time with the song, from LRCLIB (lrclib.net): a free, open
//! lyrics database that needs no account.
//!
//! Privacy: only when the user turned it on. A search sends the song's
//! title and artist, nothing else. Videos in a browser are only looked up
//! when they look like a song ([`Track::worth_asking`]). Neither song
//! names nor words are logged.

use serde::Deserialize;

const HOST: &str = "lrclib.net";
const MAX_BODY: usize = 4 * 1024 * 1024;
/// A recording this much longer or shorter is another version (s).
const SAME_LENGTH: f64 = 3.0;

/// A song as its player names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The player's app id or name.
    pub source: String,
    /// Seconds; 0 = the player doesn't say.
    pub length: f64,
    /// The cover's width and height, where it has to tell a song from a
    /// video (see [`Track::needs_cover`]).
    pub cover: Option<(usize, usize)>,
}

/// Lines and when they start (s), in order.
pub type Timed = Vec<(f64, String)>;

impl Track {
    /// Could this be a song? Browsers play everything: there it needs an
    /// album (music sites name one) or a title like "Artist - Song", so the
    /// names of ordinary videos never leave the PC. Firefox names no album
    /// and no length: there a music site shows by its square cover.
    pub fn worth_asking(&self) -> bool {
        self.named_like_a_song() || self.needs_cover() && self.cover.is_some_and(music_cover)
    }

    /// Only its cover can tell whether this is a song: a browser that names
    /// an artist, but neither album nor length.
    pub fn needs_cover(&self) -> bool {
        is_browser(&self.source) && self.length <= 0.0 && self.album.trim().is_empty() && !self.title.trim().is_empty() && !self.artist.trim().is_empty()
    }

    fn named_like_a_song(&self) -> bool {
        if self.title.trim().is_empty() || !(30.0..=1200.0).contains(&self.length) {
            return false;
        }
        let named = !self.artist.trim().is_empty();
        if is_browser(&self.source) {
            let channel = self.artist.ends_with(" - Topic") || self.artist.ends_with("VEVO");
            return named && !self.album.trim().is_empty() || channel || split_title(&self.title).is_some();
        }
        named || split_title(&self.title).is_some()
    }

    /// (artist, title) to search for, the likeliest first.
    fn names(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let artist = clean_artist(&self.artist);
        let whole = clean_title(&self.title);
        if let Some((a, t)) = split_title(&self.title) {
            // "Artist - Song" as the title: the artist is the uploader.
            out.push((clean_artist(a), clean_title(t)));
        }
        if !artist.is_empty() {
            // Unless the title is all there is to go by, it goes first.
            let at = if is_browser(&self.source) && self.album.is_empty() { out.len() } else { 0 };
            out.insert(at, (artist, whole));
        }
        out.retain(|(a, t)| !a.is_empty() && !t.is_empty());
        out.dedup();
        out
    }
}

/// Music has square covers, videos wide pictures. A page without any gets
/// the browser's own small icon, which is square too.
fn music_cover((w, h): (usize, usize)) -> bool {
    w.min(h) >= 200 && w.abs_diff(h) * 20 <= w.max(h)
}

fn is_browser(source: &str) -> bool {
    let s = source.to_lowercase();
    // Firefox's app id on Windows is a hash of where it's installed.
    let hash = s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit());
    hash || ["firefox", "mozilla", "chrom", "msedge", "microsoft edge", "brave", "opera", "vivaldi", "zen", "librewolf", "waterfox", "browser", "thorium", "arc"]
        .iter()
        .any(|b| s.contains(b))
}

fn split_title(title: &str) -> Option<(&str, &str)> {
    [" - ", " – ", " — "].iter().find_map(|d| title.split_once(d)).filter(|(a, t)| !a.trim().is_empty() && !clean_title(t).is_empty())
}

/// "Artist — Album" (Apple Music), "Artist - Topic", "ArtistVEVO".
fn clean_artist(a: &str) -> String {
    let a = a.split(" — ").next().unwrap_or(a);
    a.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim().to_owned()
}

/// Without "(Official Video)", "[2011 Remaster]", " - Remastered", "feat. …".
fn clean_title(t: &str) -> String {
    const EXTRA: [&str; 16] = [
        "official", "video", "audio", "lyric", "visuali", "remaster", "feat", "ft.", "with ", "hd", "4k", "explicit", "prod", "deluxe", "m/v", "mono",
    ];
    let extra = |s: &str| {
        let s = s.trim().to_lowercase();
        EXTRA.iter().any(|e| if e.len() <= 2 { s == *e } else { s.contains(e) })
    };
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find(['(', '[']) {
        let close = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(j) = rest[i..].find(close).map(|j| i + j) else { break };
        out.push_str(&rest[..i]);
        if !extra(&rest[i + 1..j]) {
            out.push_str(&rest[i..=j]);
        }
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    if let Some((song, tail)) = out.rsplit_once(" - ") {
        if extra(tail) && !song.trim().is_empty() {
            out = song.to_owned();
        }
    }
    for f in [" feat. ", " ft. "] {
        if let Some(i) = out.to_lowercase().find(f).filter(|i| out.is_char_boundary(*i)) {
            out.truncate(i);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Letters and digits only, to compare names.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (key(a), key(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

fn search_path(artist: &str, title: &str) -> String {
    format!("/api/search?track_name={}&artist_name={}", encode(title), encode(artist))
}

fn encode(s: &str) -> String {
    use std::fmt::Write;
    s.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

/// The hit that's this recording: same names, closest in length. Without
/// a length (0), the one most of them agree on: that's the usual recording,
/// not a live or sped up one.
fn pick(body: &[u8], artist: &str, title: &str, length: f64) -> anyhow::Result<Option<Timed>> {
    let hits: Vec<Hit> = serde_json::from_slice(body)?;
    let mut hits: Vec<(f64, bool, Timed)> = hits
        .into_iter()
        .filter(|h| alike(h.track_name.as_deref().unwrap_or(""), title) && alike(h.artist_name.as_deref().unwrap_or(""), artist))
        .filter_map(|h| Some((h.duration?, key(h.track_name.as_deref()?) == key(title), parse(h.synced_lyrics.as_deref()?))))
        .filter(|(_, _, lines)| !lines.is_empty())
        .collect();
    let length = if length > 0.0 {
        length
    } else {
        if hits.iter().any(|h| h.1) {
            hits.retain(|h| h.1);
        }
        let agree = |l: f64| hits.iter().filter(|h| (h.0 - l).abs() <= 1.0).count();
        let Some(usual) = hits.iter().map(|h| h.0).filter(|l| *l >= 30.0).max_by_key(|l| agree(*l)) else { return Ok(None) };
        usual
    };
    let mut ok: Vec<(f64, Timed)> = hits.into_iter().map(|h| ((h.0 - length).abs(), h.2)).filter(|h| h.0 <= SAME_LENGTH).collect();
    ok.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(ok.into_iter().next().map(|h| h.1))
}

/// LRC: "[01:23.45]words", several times for a repeated line. An empty line
/// is a pause in the singing.
pub fn parse(lrc: &str) -> Timed {
    let mut out = Timed::new();
    for line in lrc.lines() {
        let mut rest = line.trim();
        let mut at = Vec::new();
        while let Some((stamp, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(t) = time(stamp) else { break };
            at.push(t);
            rest = after.trim_start();
        }
        if at.is_empty() {
            continue;
        }
        // Word times: "<01:23.45>word".
        let mut words = String::new();
        let mut left = rest;
        while let Some((before, tag)) = left.split_once('<') {
            words.push_str(before);
            match tag.split_once('>') {
                Some((t, after)) if time(t).is_some() => left = after,
                _ => {
                    words.push('<');
                    left = tag;
                }
            }
        }
        words.push_str(left);
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        out.extend(at.into_iter().map(|t| (t, words.clone())));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The song starts before its first line.
    if out.first().is_some_and(|l| l.0 > 1.0 && !l.1.is_empty()) {
        out.insert(0, (0.0, String::new()));
    }
    out
}

fn time(s: &str) -> Option<f64> {
    let (m, s) = s.split_once(':')?;
    let (m, s): (u32, f64) = (m.trim().parse().ok()?, s.trim().replace(':', ".").parse().ok()?);
    (0.0..60.0).contains(&s).then(|| f64::from(m) * 60.0 + s)
}

/// Look `track` up. Blocks; `Ok(None)` = there are no timed lyrics for it.
pub fn find(track: &Track) -> anyhow::Result<Option<Timed>> {
    if !track.worth_asking() {
        return Ok(None);
    }
    for (artist, title) in track.names() {
        let body = crate::update::http_get(HOST, &search_path(&artist, &title), MAX_BODY, &mut |_, _| {})?;
        if let Some(lines) = pick(&body, &artist, &title, track.length)? {
            return Ok(Some(lines));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, album: &str, source: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), album: album.into(), source: source.into(), length: 200.0, cover: None }
    }

    #[test]
    fn ordinary_browser_videos_are_never_looked_up() {
        for b in ["308046B0AF4A39CB", "Chrome", "MSEdge", "Mozilla Firefox", "chromium"] {
            assert!(!track("My private holiday", "Some Channel", "", b).worth_asking(), "{b}");
            assert!(track("Paper Lanterns", "The Example Band", "Moonlight", b).worth_asking(), "{b}: a music site");
            assert!(track("The Example Band - Paper Lanterns (Official Video)", "Some Channel", "", b).worth_asking(), "{b}");
            assert!(track("Paper Lanterns", "The Example Band - Topic", "", b).worth_asking(), "{b}");
        }
        assert!(track("Paper Lanterns", "The Example Band", "", "Spotify.exe").worth_asking());
        assert!(!track("Paper Lanterns", "", "", "Spotify.exe").worth_asking(), "nobody to look for");
        assert!(!Track { length: 0.0, ..track("A", "B", "", "Spotify.exe") }.worth_asking());
        // Firefox: no album, no length. The cover decides.
        let firefox = |title: &str, artist: &str, cover| Track { length: 0.0, cover, ..track(title, artist, "", "308046B0AF4A39CB") };
        assert!(firefox("Paper Lanterns", "The Example Band", None).needs_cover());
        assert!(firefox("Paper Lanterns", "The Example Band", Some((256, 254))).worth_asking(), "a square cover: music");
        for cover in [None, Some((512, 288)), Some((480, 360)), Some((150, 150)), Some((0, 0))] {
            assert!(!firefox("My private holiday", "Some Channel", cover).worth_asking(), "{cover:?}");
        }
        assert!(!firefox("My private holiday", "", Some((512, 512))).worth_asking(), "nobody to look for");
        let timed = Track { cover: Some((512, 512)), ..track("My private holiday", "Some Channel", "", "Chrome") };
        assert!(!timed.worth_asking(), "browsers that tell more are still judged by that");
        assert!(!Track { length: 7200.0, ..track("A - B", "B", "", "vlc") }.worth_asking(), "a mix or a film");
    }

    #[test]
    fn names_lose_what_isnt_the_song() {
        let names = |t: Track| t.names();
        let want = ("The Example Band".to_string(), "Paper Lanterns".to_string());
        assert_eq!(names(track("Paper Lanterns (feat. Somebody) [2005 Remaster]", "The Example Band — Moonlight", "", "AppleMusic"))[0], want);
        assert_eq!(names(track("Paper Lanterns - 2011 Remaster", "The Example Band", "Moonlight", "Spotify.exe"))[0], want);
        assert_eq!(names(track("The Example Band - Paper Lanterns (Official Music Video) [HD]", "Uploads", "", "Chrome"))[0], want);
        assert_eq!(names(track("Paper Lanterns", "The Example Band - Topic", "", "Chrome"))[0], want);
        assert_eq!(clean_title("Lanterns (Part 2)"), "Lanterns (Part 2)", "that's its name");
        assert_eq!(clean_title("Открой (unclosed"), "Открой (unclosed");
    }

    #[test]
    fn lrc_lines_come_in_order() {
        let l = parse("[ar:The Example Band]\n[00:12.50]One\n[00:20.00][00:40.00]Again\n[00:30.25]\n[00:50]<00:50.1>word <00:51.0>by word <3\nnot timed\n");
        let want = [(0.0, ""), (12.5, "One"), (20.0, "Again"), (30.25, ""), (40.0, "Again"), (50.0, "word by word <3")];
        assert_eq!(l, want.map(|(t, w)| (t, w.to_string())));
        assert!(parse("no times at all").is_empty());
    }

    #[test]
    fn only_the_same_recording_counts() {
        let hit = |name: &str, artist: &str, len: f64, words: &str| {
            serde_json::json!({"trackName": name, "artistName": artist, "duration": len, "syncedLyrics": words, "plainLyrics": null, "id": 1})
        };
        let body = |h: Vec<serde_json::Value>| serde_json::to_vec(&h).unwrap();
        let all = body(vec![
            hit("Paper Lanterns (Live)", "The Example Band", 260.0, "[00:00.10]live"),
            hit("Paper Lanterns", "Another Band", 200.0, "[00:00.10]other"),
            hit("Paper Lanterns", "The Example Band", 202.0, "[00:00.10]near"),
            hit("paper lanterns", "Example Band", 200.4, "[00:00.10]this"),
            serde_json::json!({"trackName": "Paper Lanterns", "artistName": "The Example Band", "duration": 200.0, "syncedLyrics": null}),
        ]);
        let got = pick(&all, "The Example Band", "Paper Lanterns", 200.0).unwrap().unwrap();
        assert_eq!(got[0].1, "this");
        // No length from the player: the usual recording, not the odd one out.
        let many = body(vec![
            hit("Paper Lanterns", "The Example Band", 3.0, "[00:00.10]a snippet"),
            hit("Paper Lanterns", "The Example Band", 261.0, "[00:00.10]extended"),
            hit("Paper Lanterns (Sped Up)", "The Example Band", 170.0, "[00:00.10]fast"),
            hit("Paper Lanterns (Sped Up)", "The Example Band", 170.0, "[00:00.10]fast"),
            hit("Paper Lanterns (Sped Up)", "The Example Band", 170.0, "[00:00.10]fast"),
            hit("Paper Lanterns", "The Example Band", 200.0, "[00:00.10]usual"),
            hit("Paper Lanterns", "The Example Band", 200.4, "[00:00.10]usual"),
        ]);
        assert_eq!(pick(&many, "The Example Band", "Paper Lanterns", 0.0).unwrap().unwrap()[0].1, "usual");
        assert!(pick(&body(vec![]), "A", "B", 0.0).unwrap().is_none());
        assert!(pick(&body(vec![]), "A", "B", 200.0).unwrap().is_none());
        assert!(pick(b"<html>", "A", "B", 200.0).is_err());
    }

    #[test]
    fn names_are_safe_in_the_address() {
        assert_eq!(search_path("AC/DC", "Čau & ahoj?"), "/api/search?track_name=%C4%8Cau%20%26%20ahoj%3F&artist_name=AC%2FDC");
    }

    /// The real database (a folk song; prints counts only):
    /// `cargo test -p rsoverlay-core -- --ignored live_lyrics_db --nocapture`.
    #[test]
    #[ignore]
    fn live_lyrics_db_answers() {
        let body = crate::update::http_get(HOST, &search_path("The Dubliners", "Whiskey in the Jar"), MAX_BODY, &mut |_, _| {}).unwrap();
        let hits: Vec<Hit> = serde_json::from_slice(&body).unwrap();
        let timed: Vec<f64> = hits.iter().filter(|h| h.synced_lyrics.is_some()).filter_map(|h| h.duration).collect();
        println!("{} hits, timed ones last {timed:?}", hits.len());
        let t = Track { title: "Whiskey in the Jar - Remastered".into(), artist: "The Dubliners".into(), album: String::new(), source: "Spotify.exe".into(), length: timed[0], cover: None };
        let lines = find(&t).unwrap().expect("found");
        println!("{} lines, the last at {:.0} s", lines.len(), lines.last().unwrap().0);
        assert!(lines.len() > 5);
    }
}
