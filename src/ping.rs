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

/// Send one push now, on a thread of its own; a failure goes to the log. `ping test` waits on the handle for the
/// result, the running kitten lets it go.
pub fn send(url: &str, title: &str, body: &str, urgent: bool) -> std::thread::JoinHandle<Result<(), String>> {
    let a = args(url, title, body, urgent);
    std::thread::spawn(move || {
        let refs: Vec<&str> = a.iter().map(String::as_str).collect();
        // the URL holds the topic or the webhook's key: it stays out of the log
        let r = crate::update::curl(&refs).map(|_| ()).map_err(|e| e.replace(refs.last().copied().unwrap_or_default(), "(the ping URL)"));
        if let Err(e) = &r {
            crate::log(&format!("phone ping: {e}"));
        }
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
