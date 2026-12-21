//! The DJ LED sign in front of the desk (right-click > Extras > Now playing): a dot-matrix board that steps the song
//! playing, its artist and album and the time into it across, one column of dots at a time, beside
//! a spectrum analyzer with falling peak caps. Shown busy or napping, while something plays. The same sign also
//! scrolls a message a program sent (`kitten-assistant sign`), and holds a red ON AIR while the microphone is in use.

use super::*;
use tiny_skia::PathBuilder;

/// What the sign is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SignKind {
    /// the song playing: title, artist, album, time and a progress row
    #[default]
    Music,
    /// a program's message in `title`: pieces split at " | " scroll by in turn
    Message,
    /// the microphone is in use: ON AIR, standing still, and a red light that pulses
    OnAir,
}

/// What the sign shows, read from Windows' media controls (or a message, or ON AIR).
pub struct Ticker {
    pub kind: SignKind,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// seconds into the song at scene time `at`, and its length (0 = not known)
    pub pos: f32,
    pub len: f32,
    pub at: f64,
    /// the scene time this song came on: the scroll starts there, at the title
    pub since: f64,
    /// the analyzer's bars and peak caps (0..1) from the playing app's sound; None draws a made-up dance (snapshots)
    pub levels: Option<([f32; BARS], [f32; BARS])>,
}

/// The sign's box and its dark face.
const BOX: (f32, f32, f32, f32) = (14.0, 215.0, 272.0, 34.0);
const FACE: (f32, f32, f32, f32) = (18.0, 218.0, 264.0, 29.0);
/// The dot matrix: left edge, first row's center, dot pitch, columns, rows.
const MX: f32 = 76.5;
const MY: f32 = 222.0;
const PITCH: f32 = 3.0;
const COLS: usize = 67;
const ROWS: usize = 7;
/// the progress row under the text
const PROGRESS_Y: f32 = 244.5;
/// columns stepped a second
const STEP: f64 = 14.0;
/// The analyzer: bars, segments a bar, its left edge and bottom.
pub const BARS: usize = 8;
const SEGS: usize = 8;
const EQ_X: f32 = 22.5;
const EQ_BOTTOM: f32 = 243.5;

const UNLIT: Rgba = Rgba::rgb(46, 30, 30);
const AMBER: Rgba = Rgba::rgb(255, 176, 40);

/// The classic 5x7 LED font, ' ' to '~': five columns, bit 0 the top row.
const FONT: [[u8; 5]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00], [0x00, 0x00, 0x5F, 0x00, 0x00], [0x00, 0x07, 0x00, 0x07, 0x00],
    [0x14, 0x7F, 0x14, 0x7F, 0x14], [0x24, 0x2A, 0x7F, 0x2A, 0x12], [0x23, 0x13, 0x08, 0x64, 0x62],
    [0x36, 0x49, 0x56, 0x20, 0x50], [0x00, 0x05, 0x03, 0x00, 0x00], [0x00, 0x1C, 0x22, 0x41, 0x00],
    [0x00, 0x41, 0x22, 0x1C, 0x00], [0x2A, 0x1C, 0x7F, 0x1C, 0x2A], [0x08, 0x08, 0x3E, 0x08, 0x08],
    [0x00, 0x50, 0x30, 0x00, 0x00], [0x08, 0x08, 0x08, 0x08, 0x08], [0x00, 0x60, 0x60, 0x00, 0x00],
    [0x20, 0x10, 0x08, 0x04, 0x02], [0x3E, 0x51, 0x49, 0x45, 0x3E], [0x00, 0x42, 0x7F, 0x40, 0x00],
    [0x42, 0x61, 0x51, 0x49, 0x46], [0x21, 0x41, 0x45, 0x4B, 0x31], [0x18, 0x14, 0x12, 0x7F, 0x10],
    [0x27, 0x45, 0x45, 0x45, 0x39], [0x3C, 0x4A, 0x49, 0x49, 0x30], [0x01, 0x71, 0x09, 0x05, 0x03],
    [0x36, 0x49, 0x49, 0x49, 0x36], [0x06, 0x49, 0x49, 0x29, 0x1E], [0x00, 0x36, 0x36, 0x00, 0x00],
    [0x00, 0x56, 0x36, 0x00, 0x00], [0x08, 0x14, 0x22, 0x41, 0x00], [0x14, 0x14, 0x14, 0x14, 0x14],
    [0x00, 0x41, 0x22, 0x14, 0x08], [0x02, 0x01, 0x51, 0x09, 0x06], [0x32, 0x49, 0x79, 0x41, 0x3E],
    [0x7E, 0x11, 0x11, 0x11, 0x7E], [0x7F, 0x49, 0x49, 0x49, 0x36], [0x3E, 0x41, 0x41, 0x41, 0x22],
    [0x7F, 0x41, 0x41, 0x22, 0x1C], [0x7F, 0x49, 0x49, 0x49, 0x41], [0x7F, 0x09, 0x09, 0x09, 0x01],
    [0x3E, 0x41, 0x49, 0x49, 0x7A], [0x7F, 0x08, 0x08, 0x08, 0x7F], [0x00, 0x41, 0x7F, 0x41, 0x00],
    [0x20, 0x40, 0x41, 0x3F, 0x01], [0x7F, 0x08, 0x14, 0x22, 0x41], [0x7F, 0x40, 0x40, 0x40, 0x40],
    [0x7F, 0x02, 0x0C, 0x02, 0x7F], [0x7F, 0x04, 0x08, 0x10, 0x7F], [0x3E, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 0x09, 0x09, 0x09, 0x06], [0x3E, 0x41, 0x51, 0x21, 0x5E], [0x7F, 0x09, 0x19, 0x29, 0x46],
    [0x46, 0x49, 0x49, 0x49, 0x31], [0x01, 0x01, 0x7F, 0x01, 0x01], [0x3F, 0x40, 0x40, 0x40, 0x3F],
    [0x1F, 0x20, 0x40, 0x20, 0x1F], [0x3F, 0x40, 0x38, 0x40, 0x3F], [0x63, 0x14, 0x08, 0x14, 0x63],
    [0x07, 0x08, 0x70, 0x08, 0x07], [0x61, 0x51, 0x49, 0x45, 0x43], [0x00, 0x7F, 0x41, 0x41, 0x00],
    [0x02, 0x04, 0x08, 0x10, 0x20], [0x00, 0x41, 0x41, 0x7F, 0x00], [0x04, 0x02, 0x01, 0x02, 0x04],
    [0x40, 0x40, 0x40, 0x40, 0x40], [0x00, 0x01, 0x02, 0x04, 0x00], [0x20, 0x54, 0x54, 0x54, 0x78],
    [0x7F, 0x48, 0x44, 0x44, 0x38], [0x38, 0x44, 0x44, 0x44, 0x20], [0x38, 0x44, 0x44, 0x48, 0x7F],
    [0x38, 0x54, 0x54, 0x54, 0x18], [0x08, 0x7E, 0x09, 0x01, 0x02], [0x0C, 0x52, 0x52, 0x52, 0x3E],
    [0x7F, 0x08, 0x04, 0x04, 0x78], [0x00, 0x44, 0x7D, 0x40, 0x00], [0x20, 0x40, 0x44, 0x3D, 0x00],
    [0x7F, 0x10, 0x28, 0x44, 0x00], [0x00, 0x41, 0x7F, 0x40, 0x00], [0x7C, 0x04, 0x18, 0x04, 0x78],
    [0x7C, 0x08, 0x04, 0x04, 0x78], [0x38, 0x44, 0x44, 0x44, 0x38], [0x7C, 0x14, 0x14, 0x14, 0x08],
    [0x08, 0x14, 0x14, 0x18, 0x7C], [0x7C, 0x08, 0x04, 0x04, 0x08], [0x48, 0x54, 0x54, 0x54, 0x20],
    [0x04, 0x3F, 0x44, 0x40, 0x20], [0x3C, 0x40, 0x40, 0x20, 0x7C], [0x1C, 0x20, 0x40, 0x20, 0x1C],
    [0x3C, 0x40, 0x30, 0x40, 0x3C], [0x44, 0x28, 0x10, 0x28, 0x44], [0x0C, 0x50, 0x50, 0x50, 0x3C],
    [0x44, 0x64, 0x54, 0x4C, 0x44], [0x00, 0x08, 0x36, 0x41, 0x00], [0x00, 0x00, 0x7F, 0x00, 0x00],
    [0x00, 0x41, 0x36, 0x08, 0x00], [0x10, 0x08, 0x08, 0x10, 0x08],
];
/// the diamond between the pieces
const DIAMOND: [u8; 5] = [0x08, 0x1C, 0x3E, 0x1C, 0x08];

/// m:ss, the minutes padded to `digits` so the time keeps one width all song long.
fn mmss(s: f32, digits: usize) -> String {
    let s = s.max(0.0) as u32;
    format!("{:0digits$}:{:02}", s / 60, s % 60)
}

/// Accented Latin letters to the plain ones the LED font has.
fn plain(ch: char) -> char {
    match ch {
        'à'..='å' => 'a', 'À'..='Å' => 'A', 'è'..='ë' => 'e', 'È'..='Ë' => 'E', 'ì'..='ï' => 'i', 'Ì'..='Ï' => 'I',
        'ò'..='ö' | 'ø' => 'o', 'Ò'..='Ö' | 'Ø' => 'O', 'ù'..='ü' => 'u', 'Ù'..='Ü' => 'U', 'ñ' => 'n', 'Ñ' => 'N',
        'ç' => 'c', 'Ç' => 'C', 'ý' | 'ÿ' => 'y', 'Ý' => 'Y', 'ß' => 's', '‘' | '’' | '´' => '\'', '“' | '”' => '"',
        '–' | '—' => '-', '…' => '.', '\u{a0}' => ' ',
        c => c,
    }
}

/// One character's columns of dots: the LED font, trimmed to its ink, or for anything outside it the regular font
/// drawn small and thresholded onto the same seven rows.
fn glyph(font: Option<&fontdue::Font>, ch: char) -> Vec<u8> {
    let ch = plain(ch);
    if ch == ' ' {
        return vec![0; 3];
    }
    if (' '..='~').contains(&ch) {
        let g = FONT[ch as usize - 32];
        // digits keep their full five columns, so a ticking time never changes the strip's length
        if ch.is_ascii_digit() {
            return g.to_vec();
        }
        let first = g.iter().position(|&b| b != 0).unwrap_or(0);
        let last = g.iter().rposition(|&b| b != 0).unwrap_or(4);
        return g[first..=last].to_vec();
    }
    let Some(font) = font else { return DIAMOND.to_vec() };
    let (m, cov) = font.rasterize(ch, 10.0);
    let mut cols = vec![0u8; m.width];
    for yy in 0..m.height {
        // rows counted up from the baseline (row 6 sits on it)
        let row = 6 - ((m.height - 1 - yy) as i32 + m.ymin);
        if !(0..ROWS as i32).contains(&row) {
            continue;
        }
        for (x, col) in cols.iter_mut().enumerate() {
            if cov[yy * m.width + x] > 110 {
                *col |= 1 << row;
            }
        }
    }
    while cols.last() == Some(&0) {
        cols.pop();
    }
    while cols.first() == Some(&0) {
        cols.remove(0);
    }
    if cols.is_empty() { vec![0; 3] } else { cols }
}

/// A made-up music level for bar `i` (0 bass .. 7 treble) at time t, for snapshots: the low bars kick on the beat.
fn level(i: usize, t: f32) -> f32 {
    let f = i as f32;
    let beat = (t * 2.0 * PI * 2.0).sin().max(0.0).powi(6) * (1.0 - f / BARS as f32) * 0.45;
    let wave = 0.22 * (t * (3.1 + 0.7 * f) + 1.3 * f).sin() + 0.16 * (t * (7.3 - 0.4 * f) + 2.1 * f).sin();
    (0.42 - 0.03 * f + wave + beat).clamp(0.05, 1.0)
}

/// The colors a message's pieces take in turn.
const PIECE_COLORS: [Rgba; 4] = [AMBER, Rgba::rgb(255, 84, 70), Rgba::rgb(90, 180, 255), GREEN];
const ON_AIR_RED: Rgba = Rgba::rgb(255, 52, 52);

impl Ticker {
    /// A message for the sign: `a | b | c` scrolls by as three pieces in turn, each in its own color.
    pub fn message(text: &str, since: f64) -> Ticker {
        Ticker { kind: SignKind::Message, title: text.to_string(), since, ..Ticker::blank() }
    }

    /// ON AIR, while the microphone is in use.
    pub fn on_air() -> Ticker {
        Ticker { kind: SignKind::OnAir, title: "ON AIR".into(), ..Ticker::blank() }
    }

    fn blank() -> Ticker {
        Ticker {
            kind: SignKind::Music,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            pos: 0.0,
            len: 0.0,
            at: 0.0,
            since: 0.0,
            levels: Some(([0.0; BARS], [0.0; BARS])),
        }
    }

    /// Seconds into the song at scene time `t`.
    fn pos_at(&self, t: f64) -> f32 {
        let p = self.pos + (t - self.at).max(0.0) as f32;
        if self.len > 0.0 { p.min(self.len) } else { p }
    }

    /// The pieces that go by, each in its own color.
    fn pieces(&self, t: f64) -> Vec<(String, Rgba)> {
        match self.kind {
            SignKind::OnAir => return vec![(self.title.clone(), ON_AIR_RED)],
            SignKind::Message => {
                return self
                    .title
                    .split(" | ")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .enumerate()
                    .map(|(i, s)| (s.to_string(), PIECE_COLORS[i % PIECE_COLORS.len()]))
                    .collect();
            }
            SignKind::Music => {}
        }
        let mut v = vec![(self.title.clone(), AMBER)];
        if !self.artist.is_empty() {
            v.push((self.artist.clone(), Rgba::rgb(255, 84, 70)));
        }
        if !self.album.is_empty() && self.album != self.title {
            v.push((self.album.clone(), Rgba::rgb(90, 180, 255)));
        }
        let pos = self.pos_at(t);
        let digits = ((self.len.max(pos) as u32 / 60).max(1)).to_string().len();
        v.push((if self.len > 0.0 { format!("{} / {}", mmss(pos, digits), mmss(self.len, digits)) } else { mmss(pos, digits) }, GREEN));
        v
    }
}

/// Round dots of one size and color, filled as one path.
fn dots(c: &mut Canvas, pts: &[(f32, f32)], r: f32, col: Rgba) {
    if pts.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    for &(x, y) in pts {
        pb.push_circle(x, y, r);
    }
    if let Some(p) = pb.finish() {
        c.fill(&p, col);
    }
}

/// The sign's drawings that seldom change, kept between frames for the scale they were drawn at: the box with every
/// dot unlit, and the lit dots of the whole strip (redrawn when its text changes, about once a second for the time).
pub(super) struct SignCache {
    sc: f32,
    face: Pixmap,
    key: String,
    /// the strip's lit dots, then its first COLS columns again, so any window of COLS columns is one piece of it
    lit: Pixmap,
    len: usize,
}

/// Where the cached layers start, in design units (a little outside what they cover, for outlines and glows).
const FACE_AT: (f32, f32) = (BOX.0 - 2.0, BOX.1 - 2.0);
const LIT_AT: (f32, f32) = (MX - 2.5, MY - 2.5);

/// An empty layer for a design area w x h at scale `sc` (with a pixel to spare at each edge).
fn layer(w: f32, h: f32, sc: f32) -> Option<Pixmap> {
    Pixmap::new((w * sc).ceil() as u32 + 2, (h * sc).ceil() as u32 + 2)
}

/// A canvas drawing into a layer whose top-left corner is design (x, y); `Canvas::blit` puts it back there.
fn layer_canvas(pm: &mut Pixmap, x: f32, y: f32, sc: f32) -> Canvas<'_> {
    Canvas::new_at(pm, sc, -(x * sc).floor(), -(y * sc).floor())
}

/// The box, its face, the divider and every dot unlit.
fn draw_face(sc: f32) -> Option<Pixmap> {
    let (bx, by, bw, bh) = BOX;
    let mut pm = layer(bw + 4.0, bh + 4.0, sc)?;
    let c = &mut layer_canvas(&mut pm, FACE_AT.0, FACE_AT.1, sc);
    // a dark metal bezel round a black face, a thin divider between the analyzer and the text
    c.blob(&rrect(bx, by, bw, bh, 5.0), Rgba::rgb(40, 38, 48));
    c.stroke(&line(bx + 5.0, by + 1.6, bx + bw - 5.0, by + 1.6), WHITE.fade(0.18), 1.0);
    let (fx, fy, fw, fh) = FACE;
    c.fill(&rrect(fx, fy, fw, fh, 3.0), Rgba::rgb(10, 9, 13));
    c.stroke(&line(MX - 4.0, fy + 2.0, MX - 4.0, fy + fh - 2.0), Rgba::rgb(40, 38, 48), 1.0);
    let grid: Vec<(f32, f32)> =
        (0..COLS).flat_map(|x| (0..ROWS).map(move |r| (MX + x as f32 * PITCH, MY + r as f32 * PITCH))).collect();
    dots(c, &grid, 1.0, UNLIT);
    let row: Vec<(f32, f32)> = (0..COLS).map(|x| (MX + x as f32 * PITCH, PROGRESS_Y)).collect();
    dots(c, &row, 0.7, UNLIT);
    // the analyzer's segments, dark
    for i in 0..BARS {
        for j in 0..SEGS {
            let col = if j < 5 { GREEN } else if j < 7 { SAND } else { RED };
            c.fill(&rrect(EQ_X + i as f32 * 6.0, EQ_BOTTOM - 2.0 - j as f32 * 3.0, 4.0, 2.0, 0.0), col.fade(0.13));
        }
    }
    Some(pm)
}

/// The pieces laid out as columns of dots (bits, piece), a diamond between them.
fn strip(font: Option<&fontdue::Font>, pieces: &[(String, Rgba)]) -> Vec<(u8, usize)> {
    let mut strip = Vec::new();
    for (pi, (s, _)) in pieces.iter().enumerate() {
        for ch in s.chars() {
            for col in glyph(font, ch) {
                strip.push((col, pi));
            }
            strip.push((0, pi));
        }
        strip.extend([(0, pi); 3]);
        strip.extend(DIAMOND.iter().map(|&b| (b, usize::MAX)));
        strip.extend([(0, pi); 4]);
    }
    strip
}

/// Text standing still in the middle of the matrix (ON AIR): exactly COLS columns, so it never moves.
fn centered(font: Option<&fontdue::Font>, text: &str) -> Vec<(u8, usize)> {
    let mut cols: Vec<u8> = Vec::new();
    for ch in text.chars() {
        cols.extend(glyph(font, ch));
        cols.push(0);
    }
    cols.pop();
    cols.truncate(COLS);
    let left = (COLS - cols.len()) / 2;
    let mut v = vec![(0u8, 0usize); COLS];
    for (i, b) in cols.into_iter().enumerate() {
        v[left + i] = (b, 0);
    }
    v
}

/// Every lit dot of the strip, then its first COLS columns again.
fn draw_lit(strip: &[(u8, usize)], pieces: &[(String, Rgba)], sc: f32) -> Option<Pixmap> {
    let n = strip.len() + COLS;
    let mut pm = layer(n as f32 * PITCH + 5.0, ROWS as f32 * PITCH + 5.0, sc)?;
    let c = &mut layer_canvas(&mut pm, LIT_AT.0, LIT_AT.1, sc);
    let mut on: Vec<Vec<(f32, f32)>> = vec![Vec::new(); pieces.len() + 1];
    for x in 0..n {
        let (bits, pi) = strip[x % strip.len()];
        for r in 0..ROWS {
            if bits >> r & 1 == 1 {
                on[pi.min(pieces.len())].push((MX + x as f32 * PITCH, MY + r as f32 * PITCH));
            }
        }
    }
    for (g, pts) in on.iter().enumerate() {
        let col = pieces.get(g).map_or(Rgba::rgb(220, 220, 235), |p| p.1);
        // a soft glow, the lit dot, a hot center
        dots(c, pts, 1.9, col.fade(0.22));
        dots(c, pts, 1.15, col);
        dots(c, pts, 0.45, WHITE.fade(0.55));
    }
    Some(pm)
}

impl Scene {
    pub(super) fn ticker(&self, c: &mut Canvas, t: f64) {
        let Some(k) = self.ticker.as_ref() else { return };
        let tf = t as f32;
        let sc = c.sc;
        let pieces = k.pieces(t);
        let still = k.kind == SignKind::OnAir;
        let key: String = format!("{:?}\u{2}", k.kind) + &pieces.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join("\u{1}");
        let mut cache = self.sign_cache.borrow_mut();
        if cache.as_ref().map_or(true, |s| s.sc != sc) {
            let Some(face) = draw_face(sc) else { return };
            *cache = Some(SignCache { sc, face, key: String::new(), lit: Pixmap::new(1, 1).unwrap(), len: 1 });
        }
        let Some(sign) = cache.as_mut() else { return };
        if sign.key != key {
            let font = self.regular.as_ref().or(self.bold.as_ref());
            let s = if still { centered(font, &k.title) } else { strip(font, &pieces) };
            let Some(lit) = draw_lit(&s, &pieces, sc) else { return };
            sign.lit = lit;
            sign.len = s.len().max(1);
            sign.key = key;
        }
        c.blit(&sign.face, FACE_AT.0, FACE_AT.1);

        if still {
            // on air: a red light where the analyzer sits, glowing up and down, and the words standing still
            let pulse = 0.55 + 0.45 * (tf * 2.0 * PI * 0.7).sin().abs();
            let (lx, ly) = (EQ_X + 22.0, MY + 9.5);
            c.fill(&circle(lx, ly, 9.5), ON_AIR_RED.fade(0.16 * pulse));
            c.fill(&circle(lx, ly, 6.5), ON_AIR_RED.fade(0.35 + 0.5 * pulse));
            c.fill(&circle(lx - 1.8, ly - 1.8, 2.0), WHITE.fade(0.5 * pulse));
            c.clip(Some(&rrect(MX - 2.5, MY - 2.5, COLS as f32 * PITCH, ROWS as f32 * PITCH + 2.0, 0.0)));
            c.blit_shifted(&sign.lit, LIT_AT.0, LIT_AT.1, 0.0);
            c.clip(None);
            return;
        }

        // the spectrum analyzer: segments light from the bottom, green, then yellow, then red, each bar with a peak
        // cap that holds and then falls
        let mut lit: Vec<Vec<(f32, f32)>> = vec![Vec::new(); 3];
        let mut caps = Vec::new();
        for i in 0..BARS {
            let (lv, peak) = match &k.levels {
                Some((l, p)) => (l[i], p[i]),
                None => {
                    let peak = (0..16)
                        .map(|s| level(i, tf - s as f32 * 0.05) - s as f32 * 0.05 * 0.9)
                        .fold(0.0f32, f32::max);
                    (level(i, tf), peak)
                }
            };
            let n = (lv * SEGS as f32).round() as usize;
            // no cap while the bar is silent
            let cap = if peak > 0.03 { ((peak * SEGS as f32).ceil() as usize).clamp(1, SEGS) } else { 0 };
            let x = EQ_X + i as f32 * 6.0;
            for j in 0..SEGS {
                let y = EQ_BOTTOM - 2.0 - j as f32 * 3.0;
                if j < n {
                    lit[if j < 5 { 0 } else if j < 7 { 1 } else { 2 }].push((x, y));
                } else if j + 1 == cap {
                    caps.push((x, y));
                }
            }
        }
        let seg = |c: &mut Canvas, pts: &[(f32, f32)], col: Rgba| {
            if pts.is_empty() {
                return;
            }
            let mut pb = PathBuilder::new();
            for &(x, y) in pts {
                pb.push_rect(tiny_skia::Rect::from_xywh(x, y, 4.0, 2.0).unwrap());
            }
            if let Some(p) = pb.finish() {
                c.fill(&p, col);
            }
        };
        for (band, col) in [(0, GREEN), (1, SAND), (2, RED)] {
            seg(c, &lit[band], col);
        }
        seg(c, &caps, WHITE.fade(0.9));

        // the dot matrix: the cached strip slid along one column of dots at a time, seen through the matrix
        let off = ((t - k.since).max(0.0) * STEP) as usize % sign.len;
        c.clip(Some(&rrect(MX - 2.5, MY - 2.5, COLS as f32 * PITCH, ROWS as f32 * PITCH + 2.0, 0.0)));
        c.blit_shifted(&sign.lit, LIT_AT.0, LIT_AT.1, off as f32 * PITCH);
        c.clip(None);

        // how far into the song: a row of small dots that fill from the left
        if k.kind == SignKind::Music && k.len > 0.0 {
            let f = (k.pos_at(t) / k.len).clamp(0.0, 1.0);
            let filled = ((f * COLS as f32).round() as usize).min(COLS);
            let row: Vec<(f32, f32)> = (0..filled).map(|x| (MX + x as f32 * PITCH, PROGRESS_Y)).collect();
            dots(c, &row, 0.8, AMBER.fade(0.85));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The time ticks every second: its width on the sign must not change, or the whole strip jumps.
    #[test]
    fn the_time_keeps_one_width() {
        let width = |s: &str| s.chars().map(|c| glyph(None, c).len() + 1).sum::<usize>();
        let w = width(&format!("{} / {}", mmss(0.0, 1), mmss(237.0, 1)));
        for sec in [1.0, 11.0, 61.0, 71.0, 111.0, 199.0] {
            assert_eq!(width(&format!("{} / {}", mmss(sec, 1), mmss(237.0, 1))), w, "at {sec} s");
        }
        // songs past ten minutes pad the minutes the whole way
        assert_eq!(mmss(65.0, 2), "01:05");
    }
}