//! Phone ping when away (right-click > Extras): when a question or a problem has waited a while and nobody has
//! touched the PC, one push goes to the phone through an ntfy topic URL (https://ntfy.sh/...) or a Discord webhook
//! URL (`kitten-assistant ping URL`). It runs Windows' own curl.exe on a thread of its own, like the updater, so the
//! kitten never waits on the network.

/// The kind of URL: a Discord webhook takes JSON, anything else is posted as plain text (ntfy).
fn discord(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("discord.com/api/webhooks/") || u.contains("discordapp.com/api/webhooks/")
}

/// A URL the kitten will send to: https only.
pub fn valid(url: &str) -> bool {
    url.starts_with("https://") && url.len() > "https://".len() + 3 && !url.contains(char::is_whitespace)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The curl arguments for one push.
fn args(url: &str, title: &str, body: &str, urgent: bool) -> Vec<String> {
    let mut a: Vec<String> = ["-s", "-f", "-m", "20", "-X", "POST"].iter().map(|s| s.to_string()).collect();
    if discord(url) {
        a.extend(["-H".into(), "Content-Type: application/json".into()]);
        a.extend(["--data-raw".into(), format!("{{\"content\":\"**{}**\\n{}\"}}", json_escape(title), json_escape(body))]);
    } else {
        // ntfy: the title and priority go in headers (plain ASCII), the text in the body
        let title: String = title.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).collect();
        a.extend(["-H".into(), format!("Title: {title}")]);
        a.extend(["-H".into(), format!("Priority: {}", if urgent { "high" } else { "default" })]);
        a.extend(["-H".into(), "Tags: cat".into()]);
        a.extend(["--data-raw".into(), body.to_string()]);
    }
    a.push(url.to_string());
    a
}

/// How long a ping that could not go out waits before each new try, in seconds: a short drop of the network is over by
/// then.
const RETRY: [u64; 3] = [20, 60, 180];

/// Send one push now and wait for the result (`ping test`).
pub fn send(url: &str, title: &str, body: &str, urgent: bool) -> Result<(), String> {
    push(&args(url, title, body, urgent))
}

/// Send one push on a thread of its own, trying again when the network or the server is down for a moment.
pub fn send_later(url: &str, title: &str, body: &str, urgent: bool) {
    let a = args(url, title, body, urgent);
    let started = std::thread::Builder::new().name("ping".into()).spawn(move || {
        let _ = retried(&RETRY, || push(&a));
    });
    if let Err(e) = started {
        crate::log(&format!("phone ping: {e}"));
    }
}

fn push(a: &[String]) -> Result<(), String> {
    let refs: Vec<&str> = a.iter().map(String::as_str).collect();
    // the URL holds the topic or the webhook's key: it stays out of the log
    let r = crate::update::curl(&refs).map(|_| ()).map_err(|e| e.replace(refs.last().copied().unwrap_or_default(), "(the ping URL)"));
    if let Err(e) = &r {
        crate::log(&format!("phone ping: {e}"));
    }
    r
}

/// Runs `go` until it works, fails for good or `waits` is used up.
fn retried(waits: &[u64], mut go: impl FnMut() -> Result<(), String>) -> Result<(), String> {
    for w in waits {
        match go() {
            Err(e) if passing(&e) => std::thread::sleep(std::time::Duration::from_secs(*w)),
            r => return r,
        }
    }
    go()
}

/// Worth another try? Not when the server answered no (curl's exit 22: a wrong topic or webhook), except when it was
/// busy (429) or broken (5xx).
fn passing(e: &str) -> bool {
    !e.contains("curl: (22)") || e.contains("error: 429") || e.contains("error: 5")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ping_is_tried_again_only_when_that_can_help() {
        let run = |errors: &[&str]| {
            let mut tries = 0;
            let r = retried(&[0, 0, 0], || {
                tries += 1;
                errors.get(tries - 1).map_or(Ok(()), |e| Err(e.to_string()))
            });
            (r.is_ok(), tries)
        };
        let (offline, busy, gone) = ("curl: (6) Could not resolve host: ntfy.sh", "curl: (22) The requested URL returned error: 503", "curl: (22) The requested URL returned error: 404");
        assert_eq!(run(&[]), (true, 1));
        assert_eq!(run(&[offline, busy]), (true, 3));
        assert_eq!(run(&[gone]), (false, 1), "a wrong webhook stays wrong");
        assert_eq!(run(&[offline; 9]), (false, 4), "then it gives up");
    }

    #[test]
    fn discord_gets_json_and_ntfy_gets_headers() {
        let d = args("https://discord.com/api/webhooks/1/abc", "Kitten", "Question: \"go?\"", true);
        assert!(d.iter().any(|s| s == "Content-Type: application/json"));
        assert!(d.iter().any(|s| s.contains(r#"\"go?\""#)));
        let n = args("https://ntfy.sh/my-topic", "Kitten \u{1f431}", "Failed: build", false);
        assert!(n.iter().any(|s| s == "Title: Kitten "));
        assert!(n.iter().any(|s| s == "Priority: default"));
        assert_eq!(n.last().map(String::as_str), Some("https://ntfy.sh/my-topic"));
        // the text never goes through -d, which would read a file for a leading @
        assert!(n.iter().all(|s| s != "-d"));
        assert!(valid("https://ntfy.sh/x-y"));
        assert!(!valid("http://ntfy.sh/x"));
        assert!(!valid("https://ntfy.sh/a b"));
    }
}
