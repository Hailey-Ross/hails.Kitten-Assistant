//! Twitch chat (right-click > Streaming > Twitch chat): the kitten reads a channel's chat as an anonymous guest
//! (Twitch's `justinfan` login: no account, no token, it can't post) and reacts on screen. `!pet` makes it purr,
//! `!cheer` cheers for the chatter, and the first time it sees someone each day it waves hello.
//!
//! One thread keeps one connection to Twitch's chat server, answering its keep-alive pings; it reconnects after 15
//! seconds when the connection drops or goes silent (after sleep, say), and moves to another channel when `twitch=`
//! in the ini changes. What it hears waits in a queue the kitten's window empties on its next poll.

use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What chat asked of the kitten.
#[derive(Debug, PartialEq)]
pub enum Chat {
    Pet(String),
    Cheer(String),
    Hello(String),
}

static QUEUE: Mutex<VecDeque<Chat>> = Mutex::new(VecDeque::new());
static STARTED: OnceLock<()> = OnceLock::new();

/// A channel name as Twitch writes it (lower case, no `#`, letters, digits and `_`), or None.
pub fn channel(name: &str) -> Option<String> {
    let c = name.trim().trim_start_matches("https://").trim_start_matches("www.").trim_start_matches("twitch.tv/");
    let c = c.trim_start_matches('#').trim_end_matches('/').to_ascii_lowercase();
    (!c.is_empty() && c.len() <= 25 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')).then_some(c)
}

/// What chat asked since the last call. The first call starts the thread that listens.
pub fn take() -> Vec<Chat> {
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("twitch".into()).spawn(|| {
            let mut seen = Seen::default();
            loop {
                if let Some(c) = crate::win::setting("twitch").as_deref().and_then(channel) {
                    if let Err(e) = listen(&c, &mut seen) {
                        crate::log(&format!("twitch chat: {e}"));
                    }
                }
                std::thread::sleep(Duration::from_secs(15));
            }
        });
    });
    QUEUE.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default()
}

/// Chatters already greeted today.
#[derive(Default)]
struct Seen {
    day: u64,
    names: HashSet<String>,
}

impl Seen {
    /// True the first time `name` shows up on this (UTC) day.
    fn first(&mut self, name: &str) -> bool {
        let day = (crate::sessions::now() / 86400.0) as u64;
        if day != self.day {
            self.day = day;
            self.names.clear();
        }
        self.names.insert(name.to_ascii_lowercase())
    }
}

/// Chat bots never get a hello.
const BOTS: [&str; 8] = ["nightbot", "streamelements", "streamlabs", "moobot", "fossabot", "wizebot", "sery_bot", "soundalerts"];

fn listen(chan: &str, seen: &mut Seen) -> Result<(), String> {
    let mut s = TcpStream::connect("irc.chat.twitch.tv:6667").map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
    let nick = format!("justinfan{}", 10000 + (crate::sessions::now() as u64 % 89999));
    write!(s, "CAP REQ :twitch.tv/tags twitch.tv/commands\r\nNICK {nick}\r\nJOIN #{chan}\r\n").map_err(|e| e.to_string())?;
    let mut r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    // when Twitch was last heard, whether it was asked for a sign of life since, and when the setting was last read
    let (mut heard, mut asked, mut looked) = (Instant::now(), false, Instant::now());
    loop {
        // still the channel the kitten follows? Asked on a clock, so a busy chat can't put it off
        if looked.elapsed() >= Duration::from_secs(5) {
            looked = Instant::now();
            if crate::win::setting("twitch").as_deref().and_then(channel).as_deref() != Some(chan) {
                // what the old channel asked for is not for the new one
                if let Ok(mut q) = QUEUE.lock() {
                    q.clear();
                }
                return Ok(());
            }
        }
        match r.read_line(&mut line) {
            Ok(0) => return Err("Twitch closed the connection".into()),
            Ok(_) => {}
            // nothing for 5 seconds: a part of a line already read stays in `line`
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                match quiet(heard.elapsed(), asked) {
                    Quiet::Fine => {}
                    Quiet::Ask => {
                        asked = true;
                        write!(s, "PING :kitten\r\n").map_err(|e| e.to_string())?;
                    }
                    Quiet::Dead => return Err("no answer from Twitch, connecting again".into()),
                }
                continue;
            }
            Err(e) => return Err(e.to_string()),
        }
        (heard, asked) = (Instant::now(), false);
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("PING") {
            write!(s, "PONG{rest}\r\n").map_err(|e| e.to_string())?;
        } else if l.contains(" RECONNECT") && !l.contains("PRIVMSG") {
            return Err("Twitch asked for a reconnect".into());
        } else if let Some(c) = parse(l, seen) {
            if let Ok(mut q) = QUEUE.lock() {
                if q.len() < 50 {
                    q.push_back(c);
                }
            }
        }
        line.clear();
    }
}

/// What a silence of this length means.
#[derive(Debug, PartialEq)]
enum Quiet {
    Fine,
    Ask,
    Dead,
}

/// After sleep or a network drop the connection can be dead without Windows saying so: two silent minutes and the
/// kitten asks Twitch for an answer (it always gives one), another half without it and the connection is dead.
fn quiet(silent: Duration, asked: bool) -> Quiet {
    match silent.as_secs() {
        0..120 => Quiet::Fine,
        120..150 if asked => Quiet::Fine,
        120..150 => Quiet::Ask,
        _ => Quiet::Dead,
    }
}

/// One chat line: a command, a first hello, or nothing.
fn parse(line: &str, seen: &mut Seen) -> Option<Chat> {
    let (tags, rest) = match line.strip_prefix('@') {
        Some(t) => t.split_once(' ')?,
        None => ("", line),
    };
    let rest = rest.strip_prefix(':')?;
    let (prefix, rest) = rest.split_once(' ')?;
    let (cmd, rest) = rest.split_once(' ')?;
    if cmd != "PRIVMSG" {
        return None;
    }
    let text = rest.split_once(" :")?.1.trim();
    let login = prefix.split('!').next()?.to_string();
    let name = tags
        .split(';')
        .find_map(|t| t.strip_prefix("display-name="))
        .filter(|n| !n.is_empty() && n.is_ascii())
        .map_or(login.clone(), str::to_string);
    if BOTS.contains(&login.as_str()) {
        return None;
    }
    let first = seen.first(&login);
    let word = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    match word.as_str() {
        "!pet" => Some(Chat::Pet(name)),
        "!cheer" => Some(Chat::Cheer(name)),
        _ if first => Some(Chat::Hello(name)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_connection_is_asked_then_given_up() {
        let s = Duration::from_secs;
        assert_eq!(quiet(s(119), false), Quiet::Fine);
        assert_eq!(quiet(s(121), false), Quiet::Ask);
        assert_eq!(quiet(s(126), true), Quiet::Fine);
        assert_eq!(quiet(s(151), true), Quiet::Dead);
        // hours asleep: no need to ask
        assert_eq!(quiet(s(30_000), false), Quiet::Dead);
    }

    #[test]
    fn chat_lines_become_actions() {
        let mut seen = Seen::default();
        let msg = |nick: &str, text: &str| format!("@badge-info=;display-name={nick};first-msg=0;mod=0 :{lower}!{lower}@{lower}.tmi.twitch.tv PRIVMSG #chan :{text}", lower = nick.to_ascii_lowercase());
        assert_eq!(parse(&msg("NightOwl42", "hello there"), &mut seen), Some(Chat::Hello("NightOwl42".into())));
        assert_eq!(parse(&msg("NightOwl42", "again"), &mut seen), None);
        assert_eq!(parse(&msg("NightOwl42", "!pet"), &mut seen), Some(Chat::Pet("NightOwl42".into())));
        assert_eq!(parse(&msg("Someone", "!CHEER gg"), &mut seen), Some(Chat::Cheer("Someone".into())));
        assert_eq!(parse(&msg("Someone", "hi"), &mut seen), None);
        assert_eq!(parse(&msg("Nightbot", "Follow the socials!"), &mut seen), None);
        assert_eq!(parse(":tmi.twitch.tv 001 justinfan1 :Welcome, GLHF!", &mut seen), None);
        assert_eq!(channel("https://www.twitch.tv/Some_Streamer/").as_deref(), Some("some_streamer"));
        assert_eq!(channel("#bad name"), None);
    }
}
