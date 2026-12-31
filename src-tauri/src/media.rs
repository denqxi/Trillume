//! What is playing, from the media controls Windows shares between apps.

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Details,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    core::Result,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds. The length is `None` when the player does not share it.
    pub position: f64,
    pub length: Option<f64>,
    pub next: bool,
    pub previous: bool,
    /// Changes whenever there is a new cover to fetch.
    pub cover: u32,
}

/// Windows' media replies arrive on other threads, so unlike the shell calls these need
/// a multithreaded thread: anywhere else they wait forever.
fn init_com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

const TICKS_PER_SECOND: f64 = 1e7;

pub struct Watcher {
    manager: Manager,
    song: (String, String),
    cover_tries: u32,
    cover_number: u32,
    pub cover: Option<String>,
    /// The app that plays, by whatever name it gave Windows.
    pub source: String,
}

impl Watcher {
    /// Call this and `look` on a thread of their own.
    pub fn new() -> Result<Self> {
        init_com();
        Ok(Self {
            manager: Manager::RequestAsync()?.join()?,
            song: Default::default(),
            cover_tries: 0,
            cover_number: 0,
            cover: None,
            source: String::new(),
        })
    }

    pub fn look(&mut self) -> Option<Track> {
        let (session, source) = session(&self.manager, &self.source)?;
        self.source = source;
        let details = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = details.Title().ok()?.to_string();
        if title.is_empty() {
            return None;
        }
        let artist = details.Artist().unwrap_or_default().to_string();
        self.refresh_cover((title.clone(), artist.clone()), &details);

        let info = session.GetPlaybackInfo().ok()?;
        let playing = info.PlaybackStatus().ok()? == Status::Playing;
        let controls = info.Controls().ok()?;
        let (position, length) = times(&session, playing).unwrap_or((0.0, None));
        Some(Track {
            title,
            artist,
            playing,
            position,
            length,
            next: controls.IsNextEnabled().unwrap_or(false),
            previous: controls.IsPreviousEnabled().unwrap_or(false),
            cover: self.cover_number,
        })
    }

    /// Players often announce a song first and its cover a moment later, so look again
    /// for a while.
    fn refresh_cover(&mut self, song: (String, String), details: &Details) {
        const TRIES: u32 = 8;
        if song != self.song {
            self.song = song;
            self.cover_tries = 0;
        }
        if self.cover_tries == TRIES {
            return;
        }
        self.cover_tries += 1;
        let found = picture(details).ok();
        // Keep the old cover for the first moment instead of flashing the placeholder.
        let settled = found.is_some() || self.cover_tries > 2;
        if settled && found != self.cover {
            self.cover = found;
            self.cover_number += 1;
        }
    }
}

/// Which player to show, given each one's name and whether it plays. A paused player stays
/// until another one plays, so its play button never starts a different app.
/// Once it closes, nothing is shown rather than some other paused player.
fn pick(players: &[(&str, bool)], current: &str, last: &str) -> Option<usize> {
    let find = |wanted: &str, must_play: bool| {
        players.iter().position(|&(name, plays)| name == wanted && (plays || !must_play))
    };
    find(last, true)
        .or_else(|| find(current, true))
        .or_else(|| players.iter().position(|&(_, plays)| plays))
        .or_else(|| find(last, false))
}

/// The player to show, and its name. `last` is the one shown before.
fn session(manager: &Manager, last: &str) -> Option<(Session, String)> {
    let name = |s: &Session| s.SourceAppUserModelId().map(|name| name.to_string()).unwrap_or_default();
    let plays = |s: &Session| {
        s.GetPlaybackInfo().and_then(|info| info.PlaybackStatus()).is_ok_and(|status| status == Status::Playing)
    };
    let current = manager.GetCurrentSession().map(|s| name(&s)).unwrap_or_default();
    let mut all: Vec<_> = manager.GetSessions().ok()?.into_iter().map(|s| (name(&s), plays(&s), s)).collect();
    let players: Vec<_> = all.iter().map(|(name, plays, _)| (name.as_str(), *plays)).collect();
    let (name, _, session) = all.swap_remove(pick(&players, &current, last)?);
    Some((session, name))
}

fn times(session: &Session, playing: bool) -> Result<(f64, Option<f64>)> {
    const YEARS_1601_TO_1970: f64 = 11_644_473_600.0;
    let line = session.GetTimelineProperties()?;
    let seconds = |ticks: i64| ticks as f64 / TICKS_PER_SECOND;
    let start = seconds(line.StartTime()?.Duration);
    let length = seconds(line.EndTime()?.Duration) - start;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let age = now + YEARS_1601_TO_1970 - seconds(line.LastUpdatedTime()?.UniversalTime);
    let position = position_now(seconds(line.Position()?.Duration) - start, age, playing, length);
    Ok((position.unwrap_or(0.0), position.map(|_| length)))
}

/// Where the song is now, given a position reported `age` seconds ago.
fn position_now(reported: f64, age: f64, playing: bool, length: f64) -> Option<f64> {
    let since = if playing { age.max(0.0) } else { 0.0 };
    (length > 0.0).then(|| (reported + since).clamp(0.0, length))
}

fn picture(details: &Details) -> Result<String> {
    const MOST_BYTES: u64 = 8 << 20;
    let stream = details.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?.min(MOST_BYTES) as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let mut bytes = vec![0; reader.LoadAsync(size)?.join()? as usize];
    reader.ReadBytes(&mut bytes)?;
    let kind = stream.ContentType()?.to_string();
    Ok(address(&kind, &bytes))
}

/// The picture as an address a page can show.
fn address(kind: &str, bytes: &[u8]) -> String {
    // Some players list several types, and a comma would end the address early.
    let first = kind.split([',', ';']).next().unwrap_or_default().trim();
    let kind = if first.starts_with("image/") { first } else { "image/png" };
    format!("data:{kind};base64,{}", BASE64_STANDARD.encode(bytes))
}

/// Control the player named `source`, the one on show. On a new thread, since the
/// caller's may already be single-threaded.
pub fn control(action: String, source: String) {
    std::thread::spawn(move || {
        init_com();
        if let Err(e) = send(&action, &source) {
            eprintln!("cannot {action}: {e}");
        }
    });
}

fn send(action: &str, source: &str) -> Result<()> {
    let manager = Manager::RequestAsync()?.join()?;
    let Some((session, _)) = session(&manager, source) else { return Ok(()) };
    match action {
        "toggle" => session.TryTogglePlayPauseAsync()?.join()?,
        "next" => session.TrySkipNextAsync()?.join()?,
        "previous" => session.TrySkipPreviousAsync()?.join()?,
        _ => false,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_runs_on_while_playing() {
        // Players report a position and when it was true, not the current one.
        assert_eq!(position_now(10.0, 5.0, true, 200.0), Some(15.0));
        assert_eq!(position_now(10.0, 5.0, false, 200.0), Some(10.0));
        assert_eq!(position_now(198.0, 5.0, true, 200.0), Some(200.0));
        assert_eq!(position_now(10.0, -3.0, true, 200.0), Some(10.0));
        assert_eq!(position_now(0.0, 5.0, true, 0.0), None);
    }

    #[test]
    fn a_paused_player_keeps_the_island_until_another_one_plays() {
        let players = |states: [bool; 2]| [("Chrome", states[0]), ("Music", states[1])];
        // Windows calls Chrome current throughout.
        assert_eq!(pick(&players([false, true]), "Chrome", ""), Some(1));
        assert_eq!(pick(&players([false, false]), "Chrome", "Music"), Some(1));
        assert_eq!(pick(&players([true, false]), "Chrome", "Music"), Some(0));
        assert_eq!(pick(&players([true, true]), "Chrome", "Music"), Some(1));
        assert_eq!(pick(&players([false, false]), "Chrome", "Closed"), None);
        assert_eq!(pick(&[], "", "Music"), None);
    }

    #[test]
    fn a_cover_address_names_one_picture_type() {
        // Apple Music lists several, and a comma there cuts the address short.
        assert_eq!(address("image/jpeg,image/jpe,image/jpg", b"hi"), "data:image/jpeg;base64,aGk=");
        assert_eq!(address("image/png", b"hi"), "data:image/png;base64,aGk=");
        assert_eq!(address("", b"hi"), "data:image/png;base64,aGk=");
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_what_is_playing() {
        let mut watcher = Watcher::new().unwrap();
        println!("{:?}", watcher.look());
        println!("cover {:?}", watcher.cover.map(|c| (c.len(), c[..30.min(c.len())].to_string())));
    }
}
