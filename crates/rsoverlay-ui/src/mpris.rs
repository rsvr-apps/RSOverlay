//! "Now playing" on Linux: MPRIS media players on the D-Bus session bus
//! (Spotify, Firefox / Chromium tabs, VLC, mpv with a plugin, ...).
//!
//! This file has the pure half (picking which player to show, turning its
//! metadata into a [`MediaInfo`]) so it is tested everywhere; the D-Bus
//! calls are in `sys` (Linux only, `zbus` blocking API on the media
//! worker thread).

use crate::media::{MediaCommand, MediaInfo};
use std::collections::HashMap;

/// Well-known name prefix of every MPRIS player.
pub const BUS_PREFIX: &str = "org.mpris.MediaPlayer2.";

/// `PlaybackStatus` of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

impl Status {
    pub fn parse(s: &str) -> Self {
        match s {
            "Playing" => Self::Playing,
            "Paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// A metadata value, reduced to what the card reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaValue {
    Str(String),
    List(Vec<String>),
    Num(i64),
    Other,
}

/// One player as seen on the bus.
#[derive(Clone, Debug)]
pub struct Player {
    /// Full bus name (`org.mpris.MediaPlayer2.spotify`).
    pub bus: String,
    pub status: Status,
    pub meta: HashMap<String, MetaValue>,
}

impl Player {
    fn title(&self) -> &str {
        match self.meta.get("xesam:title") {
            Some(MetaValue::Str(s)) => s,
            _ => "",
        }
    }
}

/// Which player the card shows: the first one playing, else the first
/// paused one with a track, else the first with any track. `players` is
/// in a stable (sorted by bus name) order. Players that only forward
/// others (`playerctld`) never count. Pure.
pub fn pick(players: &[Player]) -> Option<&Player> {
    let usable = || players.iter().filter(|p| !p.bus.ends_with(".playerctld"));
    usable()
        .find(|p| p.status == Status::Playing)
        .or_else(|| usable().find(|p| p.status == Status::Paused && !p.title().is_empty()))
        .or_else(|| usable().find(|p| !p.title().is_empty()))
}

/// Title, artist(s) and state of a player; `source` is its display name
/// ("Spotify"), which the volume code matches against mixer apps. Pure.
pub fn media_info(p: &Player, source: &str) -> MediaInfo {
    let artist = match p.meta.get("xesam:artist") {
        Some(MetaValue::List(a)) => a.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "),
        // A few players send a bare string.
        Some(MetaValue::Str(s)) => s.clone(),
        _ => String::new(),
    };
    MediaInfo { title: p.title().to_string(), artist, source: source.to_string(), playing: p.status == Status::Playing }
}

/// The player's song for a lyrics search. Pure.
pub fn track(p: &Player, source: &str) -> rsoverlay_core::lyricsdb::Track {
    let i = media_info(p, source);
    let album = match p.meta.get("xesam:album") {
        Some(MetaValue::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let length = match p.meta.get("mpris:length") {
        Some(MetaValue::Num(us)) => *us as f64 / 1e6,
        _ => 0.0,
    };
    rsoverlay_core::lyricsdb::Track { title: i.title, artist: i.artist, album, source: i.source, length, cover: None }
}

/// A bus name's readable form when the player has no `Identity`:
/// `org.mpris.MediaPlayer2.chromium.instance123` -> `chromium`.
pub fn name_from_bus(bus: &str) -> String {
    let rest = bus.strip_prefix(BUS_PREFIX).unwrap_or(bus);
    rest.split(".instance").next().unwrap_or(rest).to_string()
}

/// The path in a `file://` address. Pure.
pub fn file_path(url: &str) -> Option<String> {
    let b = url.strip_prefix("file://")?.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).ok()
}

/// Width and height of a PNG or JPEG, from its header. Pure.
pub fn picture_size(b: &[u8]) -> Option<(usize, usize)> {
    let n = |at: usize, len: usize| Some(b.get(at..at + len)?.iter().fold(0usize, |n, x| n << 8 | usize::from(*x)));
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((n(16, 4)?, n(20, 4)?));
    }
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        match (n(at, 1)?, n(at + 1, 1)?) {
            (0xFF, 0xFF) => at += 1,
            // The frame header: precision, height, width.
            (0xFF, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) => return Some((n(at + 7, 2)?, n(at + 5, 2)?)),
            (0xFF, _) => at += 2 + n(at + 2, 2)?.max(2),
            _ => return None,
        }
    }
}

/// The MPRIS method for a transport command.
pub fn method(cmd: MediaCommand) -> &'static str {
    match cmd {
        MediaCommand::PlayPause => "PlayPause",
        MediaCommand::Next => "Next",
        MediaCommand::Previous => "Previous",
    }
}

#[cfg(target_os = "linux")]
pub use sys::{clock, cover_size, poll, report, send};

#[cfg(target_os = "linux")]
mod sys {
    use super::{media_info, method, name_from_bus, track, pick, MetaValue, Player, Status, BUS_PREFIX};
    use crate::media::{MediaCommand, MediaInfo};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    const PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    const ROOT: &str = "org.mpris.MediaPlayer2";
    const PROPS: &str = "org.freedesktop.DBus.Properties";

    static CONN: Mutex<Option<Connection>> = Mutex::new(None);

    /// The session bus connection, made once and made again after an error.
    fn connection() -> Option<Connection> {
        let mut c = CONN.lock().ok()?;
        if c.is_none() {
            match Connection::session() {
                Ok(n) => *c = Some(n),
                Err(e) => {
                    tracing::debug!("mpris: no session bus: {e}");
                    return None;
                }
            }
        }
        c.clone()
    }

    fn forget_connection() {
        if let Ok(mut c) = CONN.lock() {
            *c = None;
        }
    }

    fn meta_value(v: &Value) -> MetaValue {
        match v {
            Value::Str(s) => MetaValue::Str(s.as_str().to_string()),
            Value::Array(a) => MetaValue::List(a.iter().filter_map(|e| if let Value::Str(s) = e { Some(s.as_str().to_string()) } else { None }).collect()),
            _ => num(v).map_or(MetaValue::Other, MetaValue::Num),
        }
    }

    /// Players disagree about the type of times.
    fn num(v: &Value) -> Option<i64> {
        match v {
            Value::I64(n) => Some(*n),
            Value::U64(n) => i64::try_from(*n).ok(),
            Value::I32(n) => Some(i64::from(*n)),
            Value::U32(n) => Some(i64::from(*n)),
            Value::F64(n) => Some(*n as i64),
            _ => None,
        }
    }

    fn read_player(conn: &Connection, bus: &str) -> Option<Player> {
        let props = Proxy::new(conn, bus.to_string(), PATH, PROPS).ok()?;
        let all: HashMap<String, OwnedValue> = props.call("GetAll", &(PLAYER,)).ok()?;
        let status = match all.get("PlaybackStatus").map(|v| &**v) {
            Some(Value::Str(s)) => Status::parse(s.as_str()),
            _ => Status::Stopped,
        };
        let meta = all
            .get("Metadata")
            .and_then(|v| HashMap::<String, OwnedValue>::try_from(v.try_clone().ok()?).ok())
            .map(|m| m.iter().map(|(k, v)| (k.clone(), meta_value(v))).collect())
            .unwrap_or_default();
        Some(Player { bus: bus.to_string(), status, meta })
    }

    /// Every player on the bus, sorted by name.
    fn players(conn: &Connection) -> Option<Vec<Player>> {
        let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
        let mut names: Vec<String> = dbus.list_names().ok()?.into_iter().map(|n| n.to_string()).filter(|n| n.starts_with(BUS_PREFIX)).collect();
        names.sort();
        Some(names.iter().filter_map(|n| read_player(conn, n)).collect())
    }

    fn identity(conn: &Connection, bus: &str) -> String {
        Proxy::new(conn, bus.to_string(), PATH, ROOT)
            .ok()
            .and_then(|p| p.get_property::<String>("Identity").ok())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| name_from_bus(bus))
    }

    /// What the card shows now, `None` without a session bus or a player.
    pub fn poll() -> Option<MediaInfo> {
        let conn = connection()?;
        let Some(list) = players(&conn) else {
            forget_connection();
            return None;
        };
        let p = pick(&list)?;
        Some(media_info(p, &identity(&conn, &p.bus)))
    }

    /// The shown player's song and how far it is (s).
    pub fn clock() -> Option<(rsoverlay_core::lyricsdb::Track, f64)> {
        let conn = connection()?;
        let Some(list) = players(&conn) else {
            forget_connection();
            return None;
        };
        let p = pick(&list)?;
        let t = track(p, &identity(&conn, &p.bus));
        // Asked for by hand: the property never announces its changes.
        let at: OwnedValue = Proxy::new(&conn, p.bus.clone(), PATH, PROPS).ok()?.call("Get", &(PLAYER, "Position")).ok()?;
        Some((t, num(&at)? as f64 / 1e6))
    }

    /// The shown song's cover size. Browsers put covers in a local file.
    pub fn cover_size() -> Option<(usize, usize)> {
        let conn = connection()?;
        let list = players(&conn)?;
        let Some(MetaValue::Str(url)) = pick(&list)?.meta.get("mpris:artUrl") else { return None };
        super::picture_size(&std::fs::read(super::file_path(url)?).ok()?)
    }

    /// For `--linux-selftest`: every player on the bus and the one shown.
    pub fn report() -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let Some(conn) = connection() else {
            return "no D-Bus session bus (DBUS_SESSION_BUS_ADDRESS / $XDG_RUNTIME_DIR/bus)
".into();
        };
        let Some(list) = players(&conn) else {
            return "the session bus didn't answer
".into();
        };
        let _ = writeln!(out, "session bus: connected, {} MPRIS player(s)", list.len());
        for p in &list {
            let i = media_info(p, &identity(&conn, &p.bus));
            let _ = writeln!(out, "  {} [{}] {:?}: \"{}\" - \"{}\"", i.source, p.bus, p.status, i.title, i.artist);
        }
        match pick(&list) {
            Some(p) => {
                let _ = writeln!(out, "shown: {}", p.bus);
            }
            None => {
                let _ = writeln!(out, "shown: nothing (no player has a track)");
            }
        }
        out
    }

    /// Transport command to the player the card shows. Runs on its own
    /// thread (a stuck player must not stall the UI); `true` = sent off.
    pub fn send(cmd: MediaCommand) -> bool {
        tracing::info!("media: sending {cmd:?}");
        std::thread::Builder::new()
            .name("rso-mpris-send".into())
            .spawn(move || {
                let Some(conn) = connection() else { return };
                let Some(list) = players(&conn) else { return };
                let Some(p) = pick(&list) else { return };
                let r = Proxy::new(&conn, p.bus.clone(), PATH, PLAYER).and_then(|proxy| proxy.call_method(method(cmd), &()).map(|_| ()));
                if let Err(e) = r {
                    tracing::warn!("mpris: {} on {}: {e}", method(cmd), p.bus);
                }
            })
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(bus: &str, status: Status, title: &str, artists: &[&str]) -> Player {
        let mut meta = HashMap::new();
        if !title.is_empty() {
            meta.insert("xesam:title".to_string(), MetaValue::Str(title.to_string()));
        }
        if !artists.is_empty() {
            meta.insert("xesam:artist".to_string(), MetaValue::List(artists.iter().map(|s| s.to_string()).collect()));
        }
        meta.insert("mpris:length".to_string(), MetaValue::Num(200_500_000));
        meta.insert("xesam:album".to_string(), MetaValue::Str("Moonlight".into()));
        Player { bus: format!("{BUS_PREFIX}{bus}"), status, meta }
    }

    #[test]
    fn picture_sizes_are_read_from_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 0, 0, 0, 1, 0x20]);
        assert_eq!(picture_size(&png), Some((512, 288)));
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xFF, 0xC2, 0, 17, 8, 1, 0, 2, 0x58, 3];
        assert_eq!(picture_size(&jpg), Some((600, 256)));
        for cut in 0..jpg.len() - 1 {
            assert_eq!(picture_size(&jpg[..cut]), None);
        }
        assert_eq!(picture_size(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0xFF, 0xE0]), None);
    }

    #[test]
    fn cover_addresses_become_paths() {
        assert_eq!(file_path("file:///tmp/a%20b/%C4%8D.png").as_deref(), Some("/tmp/a b/č.png"));
        assert_eq!(file_path("file:///tmp/100%").as_deref(), Some("/tmp/100%"));
        assert_eq!(file_path("https://example.com/a.png"), None);
    }

    #[test]
    fn a_playing_player_beats_paused_ones() {
        let l = [player("a", Status::Paused, "Old", &[]), player("b", Status::Playing, "Now", &["X"]), player("c", Status::Playing, "Later", &[])];
        assert_eq!(pick(&l).unwrap().bus, "org.mpris.MediaPlayer2.b");
    }

    #[test]
    fn paused_with_a_track_beats_stopped_and_empty() {
        let l = [player("a", Status::Stopped, "", &[]), player("b", Status::Stopped, "Left over", &[]), player("c", Status::Paused, "Paused one", &[])];
        assert_eq!(pick(&l).unwrap().bus, "org.mpris.MediaPlayer2.c");
        let l = [player("a", Status::Stopped, "", &[]), player("b", Status::Stopped, "Left over", &[])];
        assert_eq!(pick(&l).unwrap().bus, "org.mpris.MediaPlayer2.b");
    }

    #[test]
    fn nothing_usable_is_none() {
        assert!(pick(&[]).is_none());
        assert!(pick(&[player("a", Status::Stopped, "", &[])]).is_none());
        // A forwarding proxy is not a player.
        assert!(pick(&[player("playerctld", Status::Playing, "Echo", &[])]).is_none());
    }

    #[test]
    fn info_joins_artists_and_flags_playing() {
        let p = player("spotify", Status::Playing, "Song", &["A", "B", ""]);
        let i = media_info(&p, "Spotify");
        assert_eq!((i.title.as_str(), i.artist.as_str(), i.source.as_str()), ("Song", "A, B", "Spotify"));
        assert!(i.playing);
        let paused = media_info(&player("x", Status::Paused, "S", &[]), "X");
        assert!(!paused.playing && paused.artist.is_empty());
    }

    #[test]
    fn a_bare_string_artist_is_accepted() {
        let mut p = player("x", Status::Playing, "T", &[]);
        p.meta.insert("xesam:artist".into(), MetaValue::Str("Solo".into()));
        assert_eq!(media_info(&p, "x").artist, "Solo");
        p.meta.insert("xesam:artist".into(), MetaValue::Other);
        assert_eq!(media_info(&p, "x").artist, "");
    }

    #[test]
    fn a_track_for_the_lyrics_has_album_and_length() {
        let mut p = player("spotify", Status::Playing, "Song", &["A"]);
        let t = track(&p, "Spotify");
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_str(), t.length), ("Song", "A", "Moonlight", 200.5));
        p.meta.insert("mpris:length".into(), MetaValue::Other);
        assert_eq!(track(&p, "Spotify").length, 0.0);
    }

    #[test]
    fn missing_title_is_empty_not_a_crash() {
        let p = player("x", Status::Playing, "", &["A"]);
        assert_eq!(media_info(&p, "x").title, "");
    }

    #[test]
    fn status_and_names() {
        assert_eq!(Status::parse("Playing"), Status::Playing);
        assert_eq!(Status::parse("Paused"), Status::Paused);
        assert_eq!(Status::parse("Stopped"), Status::Stopped);
        assert_eq!(Status::parse("whatever"), Status::Stopped);
        assert_eq!(name_from_bus("org.mpris.MediaPlayer2.spotify"), "spotify");
        assert_eq!(name_from_bus("org.mpris.MediaPlayer2.chromium.instance4242"), "chromium");
        assert_eq!(method(MediaCommand::PlayPause), "PlayPause");
        assert_eq!(method(MediaCommand::Next), "Next");
        assert_eq!(method(MediaCommand::Previous), "Previous");
    }
}
