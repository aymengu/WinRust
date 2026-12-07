//! topbar: mod widgets. The `widget` blocks of the mods run in rs-launcher (with the user's normal rights, never in this
//! elevated bar); their texts arrive in %LOCALAPPDATA%\WinRust\widgets.txt, one per line, rewritten only when one
//! changes. They sit as small pills between the tray icons and the system group. Not on a side bar: text does not fit.
use super::*;
use std::sync::Mutex;

static TEXTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STAMP: Mutex<Option<std::time::SystemTime>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|a| PathBuf::from(a).join(r"WinRust\widgets.txt"))
}

/// Once a second: the prayer-time pill, then the mods' texts. True when either changed.
pub(crate) fn poll() -> bool {
    let a = crate::adhan::tick();
    poll_mods() || a
}

/// The pills in order: the prayer times (accent colour when `true`), then the mods' widgets.
fn items() -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = if vert() { vec![] } else { crate::adhan::pill().into_iter().collect() };
    v.extend(TEXTS.lock().unwrap().iter().cloned().map(|t| (t, false)));
    v
}

/// Reads the file again when it changed; true when the texts did.
fn poll_mods() -> bool {
    let Some(f) = file() else { return false };
    let stamp = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
    if *STAMP.lock().unwrap() == stamp {
        return false;
    }
    *STAMP.lock().unwrap() = stamp;
    let new = parse(&std::fs::read_to_string(&f).unwrap_or_default());
    let mut t = TEXTS.lock().unwrap();
    let changed = *t != new;
    *t = new;
    changed
}

/// At most 6 widgets of at most 40 characters: a mod must not push the tray off the bar.
fn parse(s: &str) -> Vec<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| l.chars().take(40).collect()).take(6).collect()
}

const PAD: i32 = 10; // inside a pill, each side
const GAP: i32 = 4;

// (texts, scale and font size, when measured, width): layout() asks for the width on every mouse move, and measuring text
// through GDI each time was the one expensive thing in it
static WIDTH: Mutex<Option<(String, (u32, u32), u64, i32)>> = Mutex::new(None);

/// The width the widgets take on the bar (0 without any, or on a side bar).
pub(crate) fn width() -> i32 {
    let t = items();
    if t.is_empty() || vert() {
        return 0;
    }
    let key = t.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join("\n");
    let sig = (SCALE.get().to_bits(), opt(Opt::FontPct));
    let now = unsafe { now_ms() };
    if let Some((k, s, at, w)) = WIDTH.lock().unwrap().as_ref() {
        if *k == key && *s == sig && now.saturating_sub(*at) < 5000 {
            return *w;
        }
    }
    let w = unsafe {
        let [_, f_small, _, _] = bar_fonts();
        let dc = CreateCompatibleDC(null_mut());
        let w: i32 = t.iter().map(|(s, _)| text_size(dc, f_small, s).0 + 2 * sc(PAD) + sc(GAP)).sum();
        DeleteDC(dc);
        w + sc(GAP)
    };
    *WIDTH.lock().unwrap() = Some((key, sig, now, w));
    w
}

pub(crate) unsafe fn paint(dc: HDC, x0: i32, top: i32, bot: i32) {
    let t = items();
    if t.is_empty() || vert() {
        return;
    }
    let [_, f_small, _, _] = bar_fonts();
    let mut x = x0 + sc(GAP);
    let (pt, pb) = (top + sc(4), bot - sc(4));
    for (s, hot) in &t {
        let w = text_size(dc, f_small, s).0 + 2 * sc(PAD);
        let pill = RECT { left: x, top: pt, right: x + w, bottom: pb };
        fill(dc, pill, if *hot { pal().accent } else { mix(pal().bg, pal().hover, 0.8) }, sc(8));
        SelectObject(dc, f_small);
        text(dc, s, pill, if *hot { on_accent() } else { pal().text }, DT_CENTER);
        x += w + sc(GAP);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn caps() {
        let many = (0..9).map(|i| format!("w{i}")).collect::<Vec<_>>().join("\n");
        assert_eq!(super::parse(&many).len(), 6);
        assert_eq!(super::parse(&"x".repeat(80))[0].chars().count(), 40);
        assert_eq!(super::parse("\n  \nCPU 5%\n"), vec!["CPU 5%"]);
    }
}
