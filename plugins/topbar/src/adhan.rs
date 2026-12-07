//! topbar: the prayer-time pill (next prayer, its time and the countdown) with the adhan sound. The maths is in prayer.rs; this is
//! the part that touches Windows: the clock and time zone, the settings file in %APPDATA%\WinRust and the sound.
//! Everything is recomputed from the clock every second, so it stays right across midnight, a time-zone or daylight-saving
//! change, sleep and a changed system clock, and an edit of adhan.txt takes effect within a second.
use super::*;
use crate::prayer::{Cfg, Day, Place, Plan, julian, plan, times};
use std::sync::Mutex;
use windows_sys::Win32::System::SystemInformation::GetSystemTime;

struct St {
    cfg: Cfg,
    stamp: Option<std::time::SystemTime>,
    key: (i32, i32, i32, i64), // the date and time-zone offset (in minutes) the times below were computed for
    today: Day,
    tomorrow: Day,
    fired: Option<(f64, usize)>, // (julian date, prayer) of the adhan that already sounded
    plan: Option<Plan>,
    n: u32, // ticks so far: the settings file is checked every 5th
}

static ST: Mutex<Option<St>> = Mutex::new(None);

fn file() -> PathBuf {
    appdata_file("adhan.txt")
}

/// The settings, written with their defaults and comments the first time so there is something to edit.
fn load() -> (Cfg, Option<std::time::SystemTime>) {
    let f = file();
    if !f.exists() {
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(std::path::Path::new(".")));
        let _ = std::fs::write(&f, crate::prayer::TEMPLATE);
    }
    let stamp = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
    (Cfg::parse(&std::fs::read_to_string(&f).unwrap_or_default()), stamp)
}

/// Local date, seconds into the local day, and the offset from UTC in hours (daylight saving included) right now.
unsafe fn now() -> ((i32, i32, i32), i64, f64) {
    let (mut l, mut u): (SYSTEMTIME, SYSTEMTIME) = (zeroed(), zeroed());
    GetLocalTime(&mut l);
    GetSystemTime(&mut u);
    let (ld, ud) = ((l.wYear as i32, l.wMonth as i32, l.wDay as i32), (u.wYear as i32, u.wMonth as i32, u.wDay as i32));
    let local = |t: &SYSTEMTIME| t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    // the same instant on the local and the UTC clock: the difference is the offset
    let days = julian(ld.0, ld.1, ld.2) - julian(ud.0, ud.1, ud.2);
    let off = (days * 86400.0).round() as i64 + local(&l) - local(&u);
    (ld, local(&l), off as f64 / 3600.0)
}

fn compute(cfg: &Cfg, date: (i32, i32, i32), tz: f64) -> Day {
    let p = Place { lat: cfg.lat, lon: cfg.lon, elevation: cfg.elevation, tz };
    times(date.0, date.1, date.2, &p, &cfg.method, cfg.asr, &cfg.offsets)
}

/// The adhan: the user's adhan.wav (adhan-fajr.wav for Fajr) next to adhan.txt, else the system's notification sound.
unsafe fn sound(prayer: usize) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
    let own = [if prayer == 0 { Some("adhan-fajr.wav") } else { None }, Some("adhan.wav")].into_iter().flatten().map(appdata_file).find(|f| f.is_file());
    match own {
        Some(f) => {
            let w = wide(&f.to_string_lossy());
            let _ = PlaySoundW(windows::core::PCWSTR(w.as_ptr()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
        }
        None => {
            let w = wide("SystemAsterisk"); // the user's own "notification" sound from Windows' sound scheme
            let _ = PlaySoundW(windows::core::PCWSTR(w.as_ptr()), None, SND_ALIAS | SND_ASYNC);
        }
    }
}

/// Once a second: true when the pill's text or colour changed (the bar then repaints).
pub(crate) fn tick() -> bool {
    let mut g = ST.lock().unwrap();
    let st = g.get_or_insert_with(|| {
        let (cfg, stamp) = load();
        St { cfg, stamp, key: (0, 0, 0, 0), today: [f64::NAN; 6], tomorrow: [f64::NAN; 6], fired: None, plan: None, n: 0 }
    });
    // settings edited (looked at every 5 s: a file system call per second for nothing)
    st.n = st.n.wrapping_add(1);
    let stamp = if st.n % 5 == 1 { std::fs::metadata(file()).and_then(|m| m.modified()).ok() } else { st.stamp };
    if stamp != st.stamp {
        let (cfg, s) = load();
        st.cfg = cfg;
        st.stamp = s;
        st.key = (0, 0, 0, 0); // recompute
    }
    if !st.cfg.enabled {
        return st.plan.take().is_some();
    }
    let (date, secs, tz) = unsafe { now() };
    let key = (date.0, date.1, date.2, (tz * 60.0).round() as i64);
    if key != st.key {
        st.today = compute(&st.cfg, date, tz);
        st.tomorrow = compute(&st.cfg, crate::prayer::next_day(date.0, date.1, date.2), tz);
        st.key = key;
    }
    let new = plan(&st.today, &st.tomorrow, secs, &st.cfg);
    if let Some(i) = new.as_ref().and_then(|p| p.adhan) {
        let id = (julian(date.0, date.1, date.2), i);
        if st.fired != Some(id) {
            st.fired = Some(id); // a prayer sounds once, however many ticks fall in its minute
            if st.cfg.sound {
                unsafe { sound(i) };
            }
        }
    }
    let changed = new != st.plan;
    st.plan = new;
    changed
}

/// The pill: its text and whether it is in the accent colour.
pub(crate) fn pill() -> Option<(String, bool)> {
    ST.lock().unwrap().as_ref().and_then(|s| s.plan.as_ref()).map(|p| (p.text.clone(), p.hot))
}
