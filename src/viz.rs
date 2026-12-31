//! The LED sign's spectrum analyzer (right-click > Extras > Now playing): the sound of the app that is playing and
//! nothing else, recorded with Windows' per-process loopback (Windows 10 2004 and later) on a thread of its own, cut
//! into eight bands from bass to treble with an FFT. Other apps' sounds never reach the bars.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const BANDS: usize = 8;
/// samples per FFT (at 48 kHz: about 21 ms, bins 47 Hz apart)
const N: usize = 1024;
const RATE: u32 = 48_000;
/// the meter's range: the top segment is the loudest band of late, the bottom this many dB under it
const RANGE_DB: f32 = 36.0;

struct Shared {
    /// the media session's app to follow ("" = none)
    target: String,
    levels: [f32; BANDS],
    peaks: [f32; BANDS],
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { target: String::new(), levels: [0.0; BANDS], peaks: [0.0; BANDS] });
static STARTED: AtomicBool = AtomicBool::new(false);
/// for `audio-levels`: frames heard, frames flagged silent, the stage reached
static HEARD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUIET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static STAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LAST_ERR: Mutex<String> = Mutex::new(String::new());

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Follow this app's sound (the media session's app id, like "Spotify.exe"); "" stops listening.
pub fn follow(app: &str) {
    let mut s = shared();
    if s.target != app {
        s.target = app.to_string();
    }
    drop(s);
    if !app.is_empty() && !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(run);
    }
}

/// The bars (0..1) and their peak caps.
pub fn levels() -> ([f32; BANDS], [f32; BANDS]) {
    let s = shared();
    (s.levels, s.peaks)
}

fn target() -> String {
    shared().target.clone()
}

/// The bars and caps at rest: they fall away.
fn publish_silence() {
    let mut s = shared();
    s.levels = [0.0; BANDS];
    s.peaks = [0.0; BANDS];
}

fn run() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mut logged = String::new();
    loop {
        let app = target();
        let pid = if app.is_empty() { None } else { root_process(&app) };
        let Some(pid) = pid else {
            publish_silence();
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        match unsafe { listen(pid, &app) } {
            Ok(()) => {}
            Err(e) => {
                *LAST_ERR.lock().unwrap_or_else(|e| e.into_inner()) = e.to_string();
                // once per app, not every retry
                if logged != app {
                    crate::log(&format!("now playing: can't hear {app}: {e}"));
                    logged = app.clone();
                }
                publish_silence();
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    }
}

/// The app's first process (the one whose parent is not the same program): its whole tree is recorded, so the
/// helper process that really plays the sound (Spotify, browsers) is included.
fn root_process(app: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    // an app id is the program's name, with or without ".exe" ("Spotify.exe", "Chrome", "MSEdge"); store apps'
    // ids ("Publisher.App_hash!App") name no program
    if app.contains('!') {
        return None;
    }
    let exe = if app.to_ascii_lowercase().ends_with(".exe") { app.to_string() } else { format!("{app}.exe") };
    let mut found: Vec<(u32, u32)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..end]).eq_ignore_ascii_case(&exe) {
                found.push((e.th32ProcessID, e.th32ParentProcessID));
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    found.iter().find(|(_, parent)| !found.iter().any(|(p, _)| p == parent)).or(found.first()).map(|(p, _)| *p)
}

#[windows_core::implement(windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler, windows::Win32::System::Com::IAgileObject)]
struct Activated(isize);

impl windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: windows_core::Ref<windows::Win32::Media::Audio::IActivateAudioInterfaceAsyncOperation>) -> windows_core::Result<()> {
        unsafe { windows_sys::Win32::System::Threading::SetEvent(self.0 as _) };
        Ok(())
    }
}

impl windows::Win32::System::Com::IAgileObject_Impl for Activated_Impl {}

/// A Win32 event, closed when dropped.
struct Event(windows_sys::Win32::Foundation::HANDLE);

impl Event {
    fn new() -> windows_core::Result<Event> {
        let h = unsafe { windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if h.is_null() { Err(windows_core::Error::from_thread()) } else { Ok(Event(h)) }
    }
    fn wait(&self, ms: u32) -> bool {
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.0, ms) == 0 }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Record process `pid`'s sound until the followed app changes or its process goes away.
unsafe fn listen(pid: u32, app: &str) -> windows_core::Result<()> {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::BLOB;
    use windows::Win32::System::Variant::VT_BLOB;
    use windows_core::Interface;

    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // it only borrows `params`: dropping it would have Windows free memory on this stack
    let mut pv = std::mem::ManuallyDrop::new(PROPVARIANT::default());
    {
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: &params as *const _ as *mut u8,
        };
    }
    let done = Event::new()?;
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(done.0 as isize).into();
    let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*pv), &handler)?;
    if !done.wait(5000) {
        return Err(windows_core::Error::new(windows_core::HRESULT(0x8000_000Au32 as i32), "audio activation timed out"));
    }
    let mut hr = windows_core::HRESULT(0);
    let mut unk = None;
    op.GetActivateResult(&mut hr, &mut unk)?;
    hr.ok()?;
    let client: IAudioClient = unk.ok_or_else(|| windows_core::Error::from_hresult(windows_core::HRESULT(0x8000_4005u32 as i32)))?.cast()?;
    // 16-bit stereo at 48 kHz, converted by Windows from whatever the app plays
    let fmt = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        // room for 100 ms: read about 30 times a second, never more often than the bars are drawn
        1_000_000,
        0,
        &fmt,
        None,
    )?;
    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    STAGE.store(1, Ordering::SeqCst);

    let mut ring = vec![0.0f32; N];
    let mut at = 0usize;
    let mut fft = Fft::new();
    let mut last = Instant::now();
    let mut checked = Instant::now();
    let (mut levels, mut peaks, mut hold) = ([0.0f32; BANDS], [0.0f32; BANDS], [0.0f32; BANDS]);
    let mut gain = -60.0f32;
    let result = loop {
        std::thread::sleep(Duration::from_millis(33));
        // read every packet waiting
        let mut failed = None;
        loop {
            let n = match capture.GetNextPacketSize() {
                Ok(n) => n,
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            };
            if n == 0 {
                break;
            }
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            if let Err(e) = capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                failed = Some(e);
                break;
            }
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            HEARD.fetch_add(frames as u64, Ordering::Relaxed);
            if silent {
                QUIET.fetch_add(frames as u64, Ordering::Relaxed);
            }
            let samples = std::slice::from_raw_parts(data as *const i16, if silent { 0 } else { frames as usize * 2 });
            for f in 0..frames as usize {
                ring[at] = if silent { 0.0 } else { (samples[2 * f] as f32 + samples[2 * f + 1] as f32) / 65536.0 };
                at = (at + 1) % N;
            }
            let _ = capture.ReleaseBuffer(frames);
        }
        if let Some(e) = failed {
            break Err(e);
        }
        // the bars: jump up at once, fall back gently; each cap holds a moment, then drops
        let dt = last.elapsed().as_secs_f32().min(0.2);
        last = Instant::now();
        let db = fft.bands(&ring, at);
        // automatic gain: the loudest band of the last few seconds sets the top of the meter, so the bars use their
        // whole height at any volume; below -80 dB (silence) nothing lights
        let loudest = db.iter().cloned().fold(f32::MIN, f32::max);
        gain = loudest.max(gain - 6.0 * dt).max(-60.0);
        let mut bands = [0.0f32; BANDS];
        for (b, d) in bands.iter_mut().zip(db) {
            // curved, so the bars spread over the meter instead of crowding the top
            *b = if d < -80.0 { 0.0 } else { ((d - (gain - RANGE_DB)) / RANGE_DB).clamp(0.0, 1.0).powf(1.6) };
        }
        for i in 0..BANDS {
            levels[i] = bands[i].max(levels[i] - 1.8 * dt);
            if levels[i] >= peaks[i] {
                peaks[i] = levels[i];
                hold[i] = 0.45;
            } else if hold[i] > 0.0 {
                hold[i] -= dt;
            } else {
                peaks[i] = (peaks[i] - 0.9 * dt).max(levels[i]);
            }
        }
        {
            let mut s = shared();
            if s.target != app {
                break Ok(());
            }
            s.levels = levels;
            s.peaks = peaks;
        }
        // now and then: still the same process? (the app may have restarted)
        if checked.elapsed() > Duration::from_secs(5) {
            checked = Instant::now();
            if root_process(app) != Some(pid) {
                break Ok(());
            }
        }
    };
    let _ = client.Stop();
    result
}

/// A small radix-2 FFT over the last N samples, Hann windowed, summed into BANDS log-spaced bands.
struct Fft {
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// each band's first and last bin
    edges: [(usize, usize); BANDS],
}

impl Fft {
    fn new() -> Fft {
        let window = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();
        // 50 Hz to 16 kHz, evenly on a log scale
        let bin = |hz: f32| ((hz / (RATE as f32 / N as f32)).round() as usize).clamp(1, N / 2 - 1);
        let mut edges = [(0, 0); BANDS];
        for (i, e) in edges.iter_mut().enumerate() {
            let lo = 50.0 * (16_000.0f32 / 50.0).powf(i as f32 / BANDS as f32);
            let hi = 50.0 * (16_000.0f32 / 50.0).powf((i + 1) as f32 / BANDS as f32);
            let (a, b) = (bin(lo), bin(hi));
            *e = (a, b.max(a));
        }
        Fft { window, re: vec![0.0; N], im: vec![0.0; N], edges }
    }

    /// Band loudness in dB (0 = a full-scale sine) from the ring buffer whose oldest sample is at `start`.
    fn bands(&mut self, ring: &[f32], start: usize) -> [f32; BANDS] {
        for i in 0..N {
            self.re[i] = ring[(start + i) % N] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let mut out = [0.0; BANDS];
        for (b, &(lo, hi)) in self.edges.iter().enumerate() {
            let mut sum = 0.0f32;
            for k in lo..=hi {
                sum += self.re[k] * self.re[k] + self.im[k] * self.im[k];
            }
            // a full-scale sine reads 1.0 (the Hann window halves the N/2 a bin gets)
            let mag = sum.sqrt() / (N as f32 / 4.0);
            // the treble carries less energy in music: lift each band a little more than the last
            out[b] = 20.0 * mag.max(1e-9).log10() + 2.5 * b as f32;
        }
        out
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// `kitten-assistant audio-levels APP`: listen to APP for a few seconds and print the bars (a check, not in the usage).
pub fn print_levels(app: &str) -> Result<String, String> {
    let pid = root_process(app).ok_or_else(|| format!("no running program for {app}"))?;
    follow(app);
    let mut out = format!("listening to {app} (process {pid})\n");
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(250));
        let (l, p) = levels();
        let bar: Vec<String> = l.iter().zip(p).map(|(l, p)| format!("{:>3.0}/{:<3.0}", l * 100.0, p * 100.0)).collect();
        out.push_str(&bar.join(" "));
        out.push('\n');
    }
    follow("");
    out.push_str(&format!(
        "capturing: {}, frames heard: {}, flagged silent: {}, last error: {}",
        STAGE.load(Ordering::SeqCst) == 1,
        HEARD.load(Ordering::Relaxed),
        QUIET.load(Ordering::Relaxed),
        LAST_ERR.lock().unwrap_or_else(|e| e.into_inner())
    ));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lights_its_own_band() {
        // a 1 kHz sine at half scale: band edges 50 * 320^(i/8) put 1 kHz in band 4 (~856 Hz .. 1.6 kHz)
        let ring: Vec<f32> = (0..N).map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / RATE as f32).sin()).collect();
        let b = Fft::new().bands(&ring, 0);
        let loudest = (0..BANDS).max_by(|&x, &y| b[x].total_cmp(&b[y])).unwrap();
        assert_eq!(loudest, 4, "{b:?}");
        // about -4 dB for a half-scale sine, plus band 4's 10 dB lift; far bands sit well under it
        assert!(b[4] > 0.0 && b[4] < 12.0, "{b:?}");
        assert!(b[0] < b[4] - 40.0, "{b:?}");
    }

    #[test]
    fn silence_is_dark() {
        let b = Fft::new().bands(&vec![0.0; N], 0);
        assert!(b.iter().all(|&v| v < -80.0), "{b:?}");
    }
}
