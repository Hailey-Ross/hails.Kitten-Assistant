<h1 align="center">Kitten Assistant</h1>

<p align="center">
  <img src="docs/busy.png" alt="The kitten typing at its little computer, with a speech bubble saying &quot;Writing release notes, 12 min so far&quot;" width="480">
</p>

<p align="center">
  <a href="https://github.com/Hailey-Ross/hails.Kitten-Assistant/actions/workflows/release.yml"><img src="https://github.com/Hailey-Ross/hails.Kitten-Assistant/actions/workflows/release.yml/badge.svg" alt="Kitten Assistant Windows build"></a>
  <a href="https://github.com/Hailey-Ross/hails.Kitten-Assistant/releases/latest"><img src="https://img.shields.io/github/v/release/Hailey-Ross/hails.Kitten-Assistant?label=latest%20release" alt="Latest release"></a>
</p>

Kitten Assistant is a tiny desktop buddy for Windows. A kitten sits at a little computer on top of your taskbar and acts out whatever your background jobs are doing: it types while a build runs, waits with its chin on a paw, frowns when something fails, cheers when a job is done and naps when nothing is running. Every time it starts, it waves hello first. A speech bubble shows the current status line and how long it has been going.

Why? Long jobs (builds, renders, test runs, backups, scripts) give no sign of life while they work in the background. Anything that can write one line of text can drive the kitten, so a glance at the corner of the screen tells you whether something is still running.

> **Heads up:** it runs on Windows 10 and 11 (64-bit). It's one small exe: no installer, no runtime, no tray icon. Keep it in a folder you can write to, because it saves its settings and its updates next to the exe.

## What I'm aiming for

- **Glanceable.** One short line and a mood you can read from across the room. No windows to open, no notifications to dismiss.
- **Anything can drive it.** A command, a text file, a script in any language. If it can write a file, it can tell the kitten what it's doing.
- **Light.** It runs at the lowest CPU priority in Windows' efficiency mode, draws about 30 frames a second while busy and 15 while napping (a frame takes 1 to 2 ms to draw, well under one percent of one CPU core), draws nothing at all while the PC is locked or the screens are off, and keeps animating while a full-screen game has the focus without ever taking the focus itself.
- **Out of the way.** The window has no frame, is see-through around the kitten, has no taskbar button, and clicks on the clear parts go through to whatever is behind it.

## Getting started

1. Download `kitten-assistant.exe` from the **[latest release](https://github.com/Hailey-Ross/hails.Kitten-Assistant/releases/latest)**.
2. Put it in a folder of its own that you can write to, for example `C:\Tools\KittenAssistant`. Not Program Files: the kitten saves its settings and updates next to the exe.
3. Double-click it. A kitten appears at the bottom-right of your screen, sitting on the taskbar, asleep on its keyboard.
4. Open a terminal (PowerShell, Command Prompt or Git Bash) in that folder and try it:

   ```
   .\kitten-assistant.exe say "Trying out the kitten"
   ```

   Within two seconds it wakes up, types, and the bubble shows your line. Send it back to sleep with `.\kitten-assistant.exe idle`.
5. Close it with `.\kitten-assistant.exe quit`, or right-click the kitten and pick **Quit**.

Only one kitten runs at a time; starting a second one does nothing, so it's safe to put `kitten-assistant` at the top of every script. To start it with Windows, press Win+R, type `shell:startup`, and put a shortcut to `kitten-assistant.exe` in the folder that opens (add any options at the end of the shortcut's **Target** field).

The `experimental` pre-release on the releases page is the newest test build of `main`. Pick it only if you want to try unfinished changes: it moves on to the next stable release once one is out.

### Staying up to date

Every kitten with a build number (a numbered release, the `experimental` build, a build made with `tools\build-local.ps1`) keeps itself up to date:

- It checks GitHub **30 seconds after it starts, then every 6 hours**.
- When a stable release with a higher version or build number than its own is out, it downloads it, checks it against the SHA-256 the release publishes, swaps it in and restarts with the same options. Your status, color and position stay.
- `kitten-assistant update` checks right away. With a kitten running, that kitten checks and restarts only if there's something newer; with none running, it updates the exe and tells you in a message box.
- To turn automatic updates off, add the line `auto_update=0` to `kitten-assistant.ini` next to the exe.
- A kitten whose build number is higher than the latest release's keeps itself: it never goes back to older code.
- Pre-releases (the `experimental` build) are never installed this way, and a plain `cargo build` (no build number) never updates itself.

Update problems are written to `%TEMP%\kitten-assistant.log`.

## Telling the kitten what you're doing

```
kitten-assistant say "Building release 1.2"
kitten-assistant "Building release 1.2"
kitten-assistant idle
kitten-assistant status
kitten-assistant quit
```

For other programs to hook into:

```
kitten-assistant say "Copying: photos" --progress 3/10        a progress bar in the bubble
kitten-assistant say "Waiting: deploy" --for 5m               a line that clears itself
kitten-assistant wrap --line "Building" -- cargo build        line up while it runs, then idle or Failed
kitten-assistant do cheer "Deployed!"                         sip, refill, stretch, yawn, look, wave, pet, cheer
kitten-assistant sign "Lakers 98 | Celtics 95" --for 10m      your own message on the LED sign; `sign off`
kitten-assistant status --json                                every busy line, with mood, age and progress
kitten-assistant sessions                                     the same as tab-separated rows; `sessions clear`
kitten-assistant say "Question: deploy?" --attention --open URL   the bubble hops; a click opens URL
kitten-assistant say "Deploying" --steps "build,test,upload" --step 2   a checklist on the screen
kitten-assistant say "Unit tests: 40 of 120" --mood testing  the mood without the first word
kitten-assistant idle --cheer "Deployed!"                     end with a cheer in your words
kitten-assistant watch --log build.log --tail --background    keep a line current from a log
kitten-assistant wrap --pid 4120                              wait for a running process
kitten-assistant timer 25m Focus                              a countdown, then a cheer
kitten-assistant timer focus 25m 5m 4                         focus rounds with breaks, then a cheer
kitten-assistant history                                      what ran today (history on|off)
```

With `--progress`, the bubble also estimates the time left. An optional local HTTP endpoint (off
by default, token required) lets browser extensions, containers or other computers do the same.

These print their errors and exit with 1 instead of opening a message box. The full guide is in
[docs/USAGE.md](docs/USAGE.md#hooking-other-programs-in).

- `say` writes your line to the status file; text that isn't a command works the same without `say`. A status that is exactly one command word (`say`, `idle`, `status`, `sessions`, `do`, `wrap`, `watch`, `timer`, `history`, `calendar`, `sign`, `ping`, `twitch`, `quit`, `snapshot`, `update`, `version`, `help`) runs that command instead, so use `say` for those.
- `idle` sends the kitten back to its nap. Always end a job with it, or the kitten keeps typing.
- `status` prints the line the kitten is showing right now, or `idle` while it naps. In PowerShell, pipe it on (`kitten-assistant status | Write-Output`, or `$line = kitten-assistant status | Out-String`): a plain `$line = kitten-assistant status` gets nothing.
- The bubble's timer starts again whenever the text changes. Saying the same line again keeps the count going.
- Short lines read best (about 50 characters fit; keep to two lines, longer text may overfill, then is cut). Put the useful words first.
- **In PowerShell, add `| Out-Null`** (`kitten-assistant say "Backup" | Out-Null`), or the next line of your script can run before the status is written.
- Several programs can share one kitten: give each its own `--session NAME` (or the `KITTEN_SESSION` environment variable) on every `say` and `idle`, and each gets its own line. The kitten shows the one that matters most (problems and questions first, then work, then waiting) with "+N more", and `idle --session NAME` removes only that line.

### With agentMon

[agentMon](https://github.com/Hailey-Ross/hails.agentMon) is a desktop widget that shows what every AI agent on your PC is doing. When Kitten Assistant is installed in its usual place (`%LOCALAPPDATA%\KittenAssistant`), agentMon picks it up by itself; there's nothing to set up. It reads `kitten-assistant status --json` whenever the status files change (and every 30 seconds for lines that expire), and shows each busy line with its mood, progress bar and time left:

- **On the right project and session.** agentMon matches a line to a project and an agent session by its session name, so name sessions after the project and the task: `--session "my-project build"`. A word that also appears in the agent session's name or worktree ties the line to that session. A line without a session name shows up as "shared line, any session".
- **Questions and problems go to the top.** A `Question: ...` line (or `--mood question`) shows up as "Asking you" in agentMon's list of things to look at, and `Failed` / `Problem` lines show up there in red. `Waiting` lines count as waiting on purpose, so the session isn't flagged as stuck.
- **Progress.** `--progress` fills a bar under the session, with agentMon's own estimate of the time left.

Together with agentMon's build gate (`agentmon-run`), a long build can show its line and wait its turn in one command:

```powershell
kitten-assistant wrap --session "my-project build" --line "Building: release" -- agentmon-run -- cargo build --release | Out-Default
```

> **Never start a status with `--`.** Anything starting with `--` is read as an option, even inside quotes and even after `say`. `kitten-assistant "--check-assets hang"` is an unknown option: the status is not written, and the call prints the error and exits with 1. Put a word in front instead: `kitten-assistant "Check: --check-assets hang"`.

### The status file

Behind the scenes, the kitten reads the **first line** of a status file every 2 seconds. That means anything that can write a file can drive it, no exe call needed:

```powershell
# PowerShell
Set-Content -Path C:\jobs\status.txt -Value "Nightly backup"
```

```bash
# bash / Git Bash / WSL
echo "Running tests" > /c/jobs/status.txt
```

```python
# Python
open(r"C:\jobs\status.txt", "w").write("Training model, epoch 3")
```

| First line of the file | What the kitten does |
|------------------------|----------------------|
| any text | acts out the mood its first word picks (see below), and the bubble shows the text |
| empty, only spaces, `idle`, or no file at all | naps (after a short cheer if a job just ended) |

The default file is `status.txt` next to the exe. Pick another with `--status FILE` or the `KITTEN_STATUS` environment variable; the running kitten and every `say` / `idle` must point at the same file. In Windows PowerShell 5.1, `>` and `Out-File` write UTF-16, which the kitten can't read: use `Set-Content` or `kitten-assistant say`.

## The moods

The first word of the status line picks how the kitten acts (any case; the word ends at the first character that isn't a letter, so `Waiting:`, `waiting...` and `WAITING for CI` all count).

| Mood | First word | What you see |
|------|------------|--------------|
| Busy | anything else | types away while the mug steams; the screen shows scrolling code, progress bars, an equalizer, a spinning gear or a line graph, picked at random each time the line changes |
| Waiting | `Waiting`, `Wait` | chin on one paw, the other paw drums the desk, a bored glance at the hourglass on the screen, "..." above its head; the bubble counts "N min waiting" |
| Problem | `Failed`, `Fail`, `Error`, `Problem` | ears droop, a small frown, a blinking red X on the screen |
| Question | `Question`, `Asking`, `Ask`, `Confirm`, `Input` | a paw goes up and a question mark pulses on the screen; shows ahead of work, like a problem |
| Testing | `Testing`, `Test`, `Tests`, `Playtesting`, `Playtest`, `Checking`, `Check`, `Verifying`, `Verify`, `QA`, `Autotest`, `Regression`, `Smoke` | turns game tester: plays a little platformer with a controller, then pauses now and then to jot notes on a notepad |
| Building | `Building`, `Build`, `Rebuilding`, `Rebuild`, `Compiling`, `Compile`, `Linking`, `Packaging`, `Bundling` | types in a yellow hard hat while a brick wall goes up on the screen |
| Researching | `Researching`, `Research`, `Reading`, `Read`, `Reviewing`, `Review`, `Analyzing`, `Analyze`, `Searching`, `Search`, `Investigating`, `Investigate`, `Studying`, `Exploring`, `Digging` | puts its reading glasses on and leans in to a page scrolling on the screen, the line it's reading lit up |
| Transferring (down) | `Downloading`, `Download`, `Fetching`, `Fetch`, `Pulling`, `Pull`, `Installing`, `Install`, `Syncing`, `Sync`, `Copying`, `Copy` | types while files drop from a cloud on the screen and a progress bar fills |
| Transferring (up) | `Uploading`, `Upload`, `Pushing`, `Push`, `Deploying`, `Deploy`, `Publishing`, `Publish`, `Backing`, `Backup` | the same, with the files flying up to the cloud |
| Planning | `Thinking`, `Think`, `Planning`, `Plan`, `Designing`, `Design`, `Brainstorming`, `Pondering` | sketches on a whiteboard beside the desk (a flowchart, a chart, a mind map and more) while a checklist ticks off on the screen |
| All done | (a busy line turns idle) | for a moment: paws up, sparkles, a green tick and "all done!", then the nap. A job that ended on a problem line goes straight to sleep |
| Napping | (idle) | asleep on its keyboard, Zzz floating up, a moon and stars on the screen |

**Screens:** every mood and the nap has eight screens. The table names the first one; a new status line (or a new nap) picks one at random, never the one that mood showed last time. Waiting can show a clock, a spinner or a snail heading for a flag; testing a space shooter, a racing game, a paddle game or a catch game; building a crane, gears, falling blocks or a little house going up; and so on.

**Little breaks:** every 15 to 35 seconds while it's awake, the kitten takes a short break from its mood: a sip of coffee or a look around the room, and only now and then a big stretch or a yawn (at most one of those every 4 minutes). Now and then the mug turns out to be empty: the kitten peers in, looks annoyed, fetches a kettle, refills the mug and settles back content with a sip of the fresh coffee. A break waits for a good moment (between test rounds, after a whiteboard drawing), the mood picks up where it stopped, and a new status line that comes in during a break shows once the break is over.

| Waiting | Problem | Testing |
|---------|---------|---------|
| ![The kitten with its chin on a paw and an hourglass on the screen, bubble "Waiting: test results, 3 min waiting"](docs/waiting.png) | ![The kitten frowning with drooped ears and a red X on the screen, bubble "Failed: release build"](docs/problem.png) | ![The kitten holding a game controller, a little platformer on the screen and a notepad on the desk, bubble "Testing: regression suite, 4 min so far"](docs/testing.png) |

| Building | Researching | Downloading |
|----------|-------------|-------------|
| ![The kitten typing in a yellow hard hat while a brick wall goes up on the screen, bubble "Building: release 1.2, 12 min so far"](docs/building.png) | ![The kitten in round reading glasses, a page with one highlighted line on the screen, bubble "Reviewing: pull request 42"](docs/researching.png) | ![The kitten typing while files drop from a cloud on the screen, bubble "Downloading: Rust toolchain"](docs/downloading.png) |

| Planning | All done | Napping |
|----------|----------|---------|
| ![The kitten drawing a flowchart on a whiteboard beside the desk, a checklist with three ticks on the screen, bubble "Planning: next release"](docs/thinking.png) | ![The kitten cheering with its paws up and eyes closed, sparkles around it and a green tick on the screen, bubble "all done!"](docs/done.png) | ![The kitten asleep on its keyboard with a moon and stars on the screen](docs/nap.png) |

## The right-click menu

Drag the kitten anywhere with the left mouse button; it remembers the spot and opens there next time. Stroke its head with the pointer, back and forth, and it purrs. Double-click it for **Running now**, every busy line at a glance: the program, a dot for its mood (orange a question, red a problem, sand waiting, green working) and how long it has been up; a click on a line with a link (↗) opens it. Right-click it for its menu, a little cream card with cat ears that pops open:

| Item | What it does |
|------|--------------|
| **Running now (N)** | the same list of busy lines as a double-click |
| **Back to corner** | moves the kitten back to the bottom-right of its display and forgets the dragged-to spot |
| **Monitor** | a page listing every display (with the number Windows uses in Display settings); pick one and the kitten moves there and starts there from then on |
| **Color** | a page of portraits, the kitten in each of its 32 coats (tabbies, solids, a tuxedo, pointed, calico and tortoiseshell, and fun ones up to galaxy and rainbow), so you can see a coat before you pick it. Patched coats get new patches each time you pick them |
| **Size** | a page from 50% to 300%; the kitten resizes at once. **Default** goes back to following your display scaling |
| **Always on top** | checked keeps the kitten above other windows, including programs that make their own window always on top (many games and launchers): when one of those comes to the front, the kitten steps back in front of it. Unchecked lets windows cover it |
| **Sounds** | checked plays a Windows sound when a problem or a question becomes the line the kitten shows (off by default) |
| **Streaming** | a page for putting the kitten on stream in OBS or similar software, with or without Always on top, and for stream alerts (see below) |
| **Extras** | a page of things the kitten can do besides showing your jobs, all off until you turn them on (see below) |
| **Keep a history** | checked keeps a list of every line and how long it ran in `history.tsv` next to the status file, for 30 days (off by default) |
| **What ran today** | opens today's history in Notepad |
| **Check for Update** | checks for a newer release now; if there is one, the kitten downloads it, checks it and restarts on it, otherwise it cheers with "up to date" and a green tick on its screen |
| **Quit** | closes the kitten |

### On stream

Right-click > **Streaming** offers two ways to add the kitten to OBS (or any streaming software with the same sources) as a source of its own:

- **Browser source** (the best way): turn it on, and the kitten copies a URL like `http://127.0.0.1:47614/kitten?key=...` to the clipboard and waves. In OBS, add a **Browser** source, paste the URL, and set the width and height to the kitten's size (300 x 250 at 100%). The kitten comes through on a transparent background, whether it is on top, covered by other windows or on another display. **Copy browser source URL** copies it again. The server only answers on this computer, and only with the key (`stream-key.txt` next to the exe; delete it for a new one).
- **Show in Window Capture**: the kitten shows up in OBS's **Window Capture** list (look for kitten-assistant.exe). It still stays out of the taskbar.
- **Twitch chat**: `kitten-assistant twitch yourchannel` and the kitten reads your chat as an anonymous guest (no account, it can never post): `!pet` makes it purr, `!cheer` cheers, and the first time someone chats each day it waves "Hi NAME!". `twitch off` or unchecking the row stops it.
- **Stream alerts**: turns on the kitten's local endpoint at `127.0.0.1:47613` (only this computer can reach it, and every call needs the token in `listen-token.txt` next to the exe) and copies a ready-made URL that makes the kitten cheer, like `http://127.0.0.1:47613/do?action=cheer&text=Thanks+for+the+follow!&token=...`. Point your stream tool's follow, raid or sub alert at it (Streamer.bot, SAMMI and most others can fetch a URL); change `action` to `wave` or the `text` to your own words. **Copy alert URL** copies it again.

### Extras

Right-click > **Extras** holds the kitten's other jobs. Each one is off until you check it, and none of them gets in the way of the status lines: a job's line always comes first.

| Item | What it does |
|------|--------------|
| **PC stats while napping** | while nothing runs, the kitten's screen shows CPU and memory use instead of the night sky |
| **Now playing** | while music plays (Spotify, a browser, any player Windows shows in its media controls), an LED sign lights up in front of the desk, busy or napping: the song, artist, album and time scroll across it in dot-matrix letters, and a spectrum analyzer dances to the sound of the app that plays it (only that app: other sounds on the PC don't move it; this needs Windows 11, and on Windows 10 the song still scrolls but the bars stay dark). The napping bubble says what is playing too |
| **Stretch reminders** | after 50 minutes at the PC the kitten stretches and asks you to stand up. Time away (5 minutes without a key press or mouse move) starts the count over. `remind_stretch=N` in the ini sets other minutes |
| **Water reminders** | the same every 60 minutes, with a sip (`remind_water=N`) |
| **Meeting heads-up** | 10 minutes before each meeting the kitten counts down to it, and says when it starts (`calendar_lead=N` for other minutes). Give it your calendar first: `kitten-assistant calendar URL`, with your calendar's private .ics link (Google Calendar calls it the "secret address in iCal format"; Outlook gives one when you publish a calendar) or an .ics file. `kitten-assistant calendar` shows the next meeting; unchecking the row (or `calendar off`) stops it |
| **On air sign** | while OBS streams or records, the kitten puts on a headset and the LED sign lights up a red ON AIR. The kitten asks OBS through its WebSocket server (OBS 28 or later, on by default on most setups: Tools > WebSocket Server Settings) on this PC only. It finds the port and any password in OBS's own settings; `obs_port=` and `obs_password=` in the ini win over them |
| **Quiet in games and slideshows** | while a full-screen game, a full-screen app or a presentation runs, the bubble doesn't hop, no sound plays and break reminders wait until it ends |
| **Battery heads-up** | on a laptop running on battery at 20% or less, the kitten's screen shows a nearly empty battery and a line asks for the charger (again at 10%, with a hop); plugging in clears it. A PC without a battery never sees it |
| **Ctrl+Alt+K hides it** | the shortcut hides the kitten and brings it back (it draws nothing while hidden, unless a browser source is showing it). If another program already uses Ctrl+Alt+K, the kitten says so |
| **Always send crash reports** | after a crash, the kitten asks on its next start (right-click > **Crash report waiting**: show the report, send it, or don't). With this row checked it sends without asking. See [Crash reports and usage counts](#crash-reports-and-usage-counts) |
| **Share usage counts** | off until you check it: once a day the kitten sends how often each command, feature and menu was used, as named counts only, never text. Unchecking it deletes the counts not yet sent |
| **Phone ping when away** | a question or a problem that has waited 5 minutes while you've been away from the PC for 5 minutes goes to your phone, once per line. Give it a place to send first: `kitten-assistant ping URL` with an [ntfy](https://ntfy.sh) topic URL (free, no account: install the ntfy app and subscribe to the same topic) or a Discord webhook URL, then `kitten-assistant ping test`. `ping_after=N` sets other minutes, `ping_text=0` sends a plain "something is waiting" without the line's text. Unchecking the row (or `ping off`) stops it |

The LED sign takes messages too, from you or any script: `kitten-assistant sign "Lakers 98 | Celtics 95 | 4th quarter 2:31"` scrolls each piece in its own color, busy or napping, until `sign off` (`--for 10m` takes it down on its own; the local endpoint has `/sign` for the same). ON AIR comes first, then a message, then the song.

| Now playing | PC stats while napping |
|-------------|------------------------|
| ![The kitten typing in a hard hat behind a black LED sign on the front of the desk: a spectrum analyzer with green, yellow and red bars on the left, "Clair de Lune" in amber dot-matrix letters scrolling across the rest](docs/nowplaying.png) | ![The kitten asleep on its keyboard, its screen showing CPU and RAM meters](docs/stats.png) |

| On air sign | Your own message on the sign |
|-------------|------------------------------|
| ![The kitten typing in a headset with a microphone boom, the LED sign in front of the desk showing ON AIR in red letters beside a glowing red light](docs/onair.png) | ![The kitten asleep at the desk while the LED sign scrolls a basketball score in amber, red and blue dot-matrix letters](docs/sign.png) |

| Running now (double-click) | Petting |
|----------------------------|---------|
| ![The Running now card: four busy lines, each with a colored mood dot, the program's name under it and how long it has been up](docs/menu-board.png) | ![The kitten with its eyes closed and its head tilted, purring, with little pink hearts floating up](docs/pet.png) |

Monitor, Color, Size, Streaming and Extras slide in as pages with a back button. The keyboard works too: the arrow keys move, Enter or Space picks, Left or Backspace goes back, and Escape goes back or closes the menu. Clicking anywhere else closes it.

Every choice is saved in `kitten-assistant.ini` next to the exe. Delete that file to go back to all the defaults.

<p align="center">
  <img src="docs/menu.png" alt="The Color page of the menu: a grid of kitten portraits, one per coat, with &quot;Russian blue&quot; under the hovered one" width="420">
</p>

<p align="center">
  <img src="docs/menu-streaming.png" alt="The Streaming page of the menu: Browser source (checked), Copy browser source URL, Show in Window Capture, Stream alerts, Copy alert URL, Twitch chat" width="300">
  <img src="docs/menu-extras.png" alt="The Extras page of the menu: PC stats while napping, Now playing, Stretch reminders, Water reminders, Meeting heads-up, On air sign, Phone ping when away, Quiet in games and slideshows, Battery heads-up, Ctrl+Alt+K hides it, Always send crash reports, Share usage counts" width="300">
</p>

## Options

| Option | Meaning |
|--------|---------|
| `--status FILE` | the status file to watch or write (default `status.txt` next to the exe, or `%KITTEN_STATUS%`) |
| `--scale N` | size multiplier for this run; wins over right-click > Size (default: the saved size, else the screen's scaling) |
| `--monitor N` | start on display N and save it as the default |
| `--x N --y N` | start position in screen pixels (default: bottom-right of the default display) |

Options can go before or after the command. `kitten-assistant version` (or `--version`) prints the version and `kitten-assistant help` (or `--help`, `-h`, `/?`) the command summary. Errors print too, with exit code 1; a message box only opens when there is no terminal to print to, like a shortcut.

## Found something?

| What you see | What to check |
|--------------|---------------|
| The kitten never wakes up | The kitten and your script use different status files. Use the same `--status` path or `KITTEN_STATUS` for both. |
| A script hangs on a `kitten-assistant` call | A message box is waiting for OK (maybe behind other windows). That only happens with no terminal or pipe to print to: pipe the call's output. The error is usually a status that started with `--`. |
| It keeps typing after the job ended | The job stopped before it wrote `idle`. |
| Nothing happens when I start it | A kitten is already running (maybe dragged off-screen): run `kitten-assistant quit` and start it again. |
| My screenshot has no kitten | Ordinary screenshot tools may miss see-through windows. Use `snapshot` (see below). |

### Crash reports and usage counts

When the kitten crashes, it saves a crash report next to the exe (`reports\`) and asks about it on its next start: its line says so, and right-click > **Crash report waiting** shows the report in Notepad, sends it, or deletes it. Nothing is sent unless you say so, or you checked **Always send crash reports**. **Share usage counts** stays off until you turn it on.

Reports go to submit.hails.app, signed with a key the kitten makes for your install the first time it sends anything (kept encrypted for your Windows account, never in the exe). A report holds the crash line, the version, Windows 10 or 11, a backtrace and the end of the kitten's log. Before anything is sent, the kitten replaces anything that looks like a password, token, key or private calendar or webhook link with `[secret]`. Paths and names stay, so the bug can be found. A build without a build number never sends anything.

Errors are written to `%TEMP%\kitten-assistant.log`. Still stuck? Open an [issue](https://github.com/Hailey-Ross/hails.Kitten-Assistant/issues/new) with what you did, what you saw and that log.

The **[full guide](docs/USAGE.md)** covers every command and option, the status file rules, scripts in several languages, recipes (wrappers, scheduled tasks, jobs on another computer, several jobs at once), the settings file and more troubleshooting.

## For developers

You need Rust on Windows 10 or 11 ([rustup.rs](https://rustup.rs)).

```
git clone https://github.com/Hailey-Ross/hails.Kitten-Assistant
cd hails.Kitten-Assistant
cargo build --release
cargo test --release
```

The exe lands in `target\release\kitten-assistant.exe`. A plain `cargo build` is build 0, a dev build: it shows "(dev build)" under `version` and in the right-click menu, and never updates itself. `powershell -File tools\build-local.ps1` builds it with a build number (the newest Actions run plus one, read with the GitHub CLI, or `-Build <n>`): that kitten keeps itself until a release built after it comes out, then updates to it.

Changing how it draws? `cargo test --release -- --ignored --nocapture --test-threads=1 frame_` prints the time per frame for every mood (`FRAME_COST`), per drawing step (`FRAME_PART`) and one hash over the pixels of many frames (`FRAME_HASH`). A speed-up that leaves the hash the same draws exactly the same picture.

```
src/main.rs     command line, window, timers, see-through window output
src/scene.rs    the kitten, its moods, the desk and computer, and their animation
src/scene/      the computer's screens for each mood, and the LED sign (ticker.rs)
src/stream.rs   the browser source for OBS
src/listen.rs   the local endpoint (stream alerts, other programs)
src/media.rs    what is playing, from Windows' media controls
src/viz.rs      the playing app's sound, recorded alone, into the analyzer's bands
src/calendar.rs the meeting heads-up (.ics calendars)
src/pcstats.rs  CPU and memory use
src/brain.rs    what the kitten does: the mood's loop or one short break at a time
src/sessions.rs one line per program, and which one the kitten shows
src/watch.rs    following a log or a process (watch, wrap --pid)
src/history.rs  the history of lines (history.tsv)
src/menu.rs     the right-click menu (pages, coat portraits, keyboard)
src/canvas.rs   drawing helpers (shapes, outline, text, word wrap)
src/update.rs   the self-updater (newest stable release, SHA-256 check, swap and restart)
docs/USAGE.md   the full guide
```

The art is drawn in code every frame with [tiny-skia](https://crates.io/crates/tiny-skia) (there are no image files), text uses [fontdue](https://crates.io/crates/fontdue) with Segoe UI from the Windows fonts folder, and each frame goes to Windows as a per-pixel-alpha layered window, so the kitten has soft edges on any wallpaper.

### How releases are made

The workflow in [`.github/workflows/release.yml`](.github/workflows/release.yml) tests and builds the exe on every push.

- A push to `main` replaces the `experimental` pre-release with the new build. Installed kittens never update to it; it updates itself to the next stable release built after it.
- Publishing a GitHub release (not a pre-release) whose tag is `v` plus the version in `Cargo.toml` (for example `v0.1.1`) builds the exe for it and attaches `kitten-assistant.exe`, its `.sha256` and a `release.json` with the version and build number. That's what installed kittens update to. A tag that doesn't match the version fails the build.

### Snapshots

`snapshot` renders one frame to a PNG without opening a window, handy for checking art changes. The pictures in this README come from:

```
kitten-assistant snapshot busy.png --busy "Writing release notes" --minutes 12 --bg 6a8caf
kitten-assistant snapshot testing.png --busy "Testing: regression suite" --minutes 4 --bg 6a8caf
kitten-assistant snapshot building.png --busy "Building: release 1.2" --minutes 12 --bg 6a8caf
kitten-assistant snapshot researching.png --busy "Reviewing: pull request 42" --bg 6a8caf
kitten-assistant snapshot downloading.png --busy "Downloading: Rust toolchain" --time 3.4 --bg 6a8caf
kitten-assistant snapshot thinking.png --busy "Planning: next release" --time 4.4 --bg 6a8caf
kitten-assistant snapshot waiting.png --busy "Waiting: test results" --minutes 3 --time 4.2 --bg 6a8caf
kitten-assistant snapshot problem.png --busy "Failed: release build" --bg 6a8caf
kitten-assistant snapshot done.png --done --time 3.3 --bg 6a8caf
kitten-assistant snapshot nap.png --bg 6a8caf
kitten-assistant snapshot nowplaying.png --busy "Building: release" --nap music --time 0.05 --bg 6a8caf
kitten-assistant snapshot onair.png --busy "Live: speedrun practice" --onair --bg 6a8caf
kitten-assistant snapshot sign.png --sign "Lakers 98 | Celtics 95 | 4th quarter 2:31" --time 2.0 --bg 6a8caf
kitten-assistant snapshot pet.png --busy "Writing release notes" --event pet@0.45 --bg 6a8caf
kitten-assistant snapshot stats.png --nap stats --bg 6a8caf
kitten-assistant snapshot menu.png --menu color --hover 10
kitten-assistant snapshot menu-streaming.png --menu stream
kitten-assistant snapshot menu-extras.png --menu extras --hover 5
kitten-assistant snapshot menu-board.png --menu board --hover 0
```

`--time SECONDS` picks the animation moment and `--scale N` the size (default 2). `--screen N` picks the mood's screen 0-7 (typing: 0 code, 1 progress bars, 2 equalizer, 3 gear, 4 graph), `--sip` draws a coffee sip, `--coat NAME` picks a color (for example `--coat "Gray tabby"`) and `--seed N` moves the patches on patched coats. `--nap stats` and `--nap music` show the PC stats screen and the LED sign with a made-up song (its analyzer dances to made-up music too), `--sign TEXT` puts a message on the sign, `--onair` shows the headset and ON AIR, and `--menu main|board|monitor|color|size|stream|extras` draws the menu instead (`--hover N` highlights a row or a coat). The menu shots are cropped to the card afterward. Leave out `--bg` for a transparent PNG.

### A greeting GIF

`tools\greeting-gif.ps1` makes a looping animation of the kitten waving hello with your own words in its bubble, for a GitHub profile, a website or a chat. It uses your kitten's coat unless you pick one, and needs ffmpeg.

```
powershell -File tools\greeting-gif.ps1 -Text "Hi, welcome to my GitHub!" -Sub "make yourself at home" -Out greeting.webp
```

The background is see-through, so one file fits any page, light or dark. `-Out` picks the file type: `.webp` (the default, smallest, soft edges), `.png` (an animated PNG, the same soft edges, about twice the size) or `.gif`. A GIF can only be fully see-through or not at all, which leaves jagged edges, so for a GIF give the page's color with `-Background` (GitHub dark `0d1117`, light `ffffff`).

## License

MIT. See [LICENSE](LICENSE).
