//! Prayer times from the sun's position: no network, no data files, so they are right offline and for any date. The sun's
//! declination and the equation of time come from the low-precision astronomical series (good to a few seconds); each prayer is
//! the moment the sun reaches the angle its method defines. Pure maths on purpose: it is unit-tested against published timetables.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Isha {
    Angle(f64),
    /// Minutes after Maghrib (Umm al-Qura).
    After(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Method {
    pub fajr: f64, // degrees below the horizon
    pub isha: Isha,
}

/// The calculation methods by the names used in adhan.txt.
pub(crate) fn method(name: &str) -> Option<Method> {
    let m = |fajr, isha| Some(Method { fajr, isha: Isha::Angle(isha) });
    match name.trim().to_lowercase().as_str() {
        "algeria" | "algiers" | "dz" => m(18.0, 17.0), // Ministry of Religious Affairs and Wakfs
        "mwl" | "muslim-world-league" => m(18.0, 17.0),
        "egypt" => m(19.5, 17.5),
        "karachi" => m(18.0, 18.0),
        "isna" | "north-america" => m(15.0, 15.0),
        "makkah" | "umm-al-qura" => Some(Method { fajr: 18.5, isha: Isha::After(90.0) }),
        "france" | "uoif" => m(12.0, 12.0),
        _ => None,
    }
}

/// Hours of the day, local clock, in the order fajr, sunrise, dhuhr, asr, maghrib, isha. NaN where the sun never reaches the
/// angle (high latitudes in summer).
pub(crate) type Day = [f64; 6];

pub(crate) struct Place {
    pub lat: f64,
    pub lon: f64,
    pub elevation: f64, // metres: the horizon dips with height, sunrise comes a little earlier and sunset later
    pub tz: f64,        // hours east of UTC at that date
}

fn rad(d: f64) -> f64 { d.to_radians() }
fn deg(r: f64) -> f64 { r.to_degrees() }
fn fix(a: f64, m: f64) -> f64 { a - m * (a / m).floor() }

/// Julian date at 0h UT of a Gregorian date.
pub(crate) fn julian(mut y: i32, mut m: i32, d: i32) -> f64 {
    if m <= 2 {
        y -= 1;
        m += 12;
    }
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y as f64 + 4716.0)).floor() + (30.6001 * (m as f64 + 1.0)).floor() + d as f64 + b - 1524.5
}

/// (declination in degrees, equation of time in hours) at a Julian date.
fn sun(jd: f64) -> (f64, f64) {
    let d = jd - 2451545.0;
    let g = rad(fix(357.529 + 0.98560028 * d, 360.0));
    let q = fix(280.459 + 0.98564736 * d, 360.0);
    let l = rad(fix(q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin(), 360.0));
    let e = rad(23.439 - 0.00000036 * d);
    let ra = deg((e.cos() * l.sin()).atan2(l.cos())) / 15.0;
    (deg((e.sin() * l.sin()).asin()), q / 15.0 - fix(ra, 24.0))
}

struct Ctx {
    jd: f64,
    lat: f64,
}

impl Ctx {
    fn mid_day(&self, t: f64) -> f64 { fix(12.0 - sun(self.jd + t).1, 24.0) }

    /// The time the sun is `angle` degrees below the horizon, before noon (`ccw`) or after it.
    fn at_angle(&self, angle: f64, t: f64, ccw: bool) -> f64 {
        let decl = rad(sun(self.jd + t).0);
        let lat = rad(self.lat);
        let x = (-rad(angle).sin() - decl.sin() * lat.sin()) / (decl.cos() * lat.cos());
        let h = deg(x.acos()) / 15.0; // NaN when |x| > 1
        self.mid_day(t) + if ccw { -h } else { h }
    }

    /// Asr: the shadow is `factor` times the object (1 Shafi'i, Maliki, Hanbali; 2 Hanafi) plus its noon shadow.
    fn asr(&self, factor: f64, t: f64) -> f64 {
        let decl = sun(self.jd + t).0;
        let a = -deg((1.0 / (factor + rad((self.lat - decl).abs()).tan())).atan());
        self.at_angle(a, t, false)
    }
}

/// The six times of one date. `offsets` are minutes added to each, the way local authorities add a precaution.
pub(crate) fn times(y: i32, m: i32, d: i32, p: &Place, meth: &Method, asr_factor: f64, offsets: &[f64; 6]) -> Day {
    let c = Ctx { jd: julian(y, m, d) - p.lon / 360.0, lat: p.lat };
    let horizon = 0.833 + 0.0347 * p.elevation.max(0.0).sqrt();
    let mut t = [5.0, 6.0, 12.0, 13.0, 18.0, 18.0].map(|h| h / 24.0);
    let mut out = [0.0; 6];
    for _ in 0..3 {
        // each pass moves the sun to where it was at the previous estimate: three passes settle to well under a second
        out = [
            c.at_angle(meth.fajr, t[0], true),
            c.at_angle(horizon, t[1], true),
            c.mid_day(t[2]),
            c.asr(asr_factor, t[3]),
            c.at_angle(horizon, t[4], false),
            match meth.isha {
                Isha::Angle(a) => c.at_angle(a, t[5], false),
                Isha::After(_) => c.at_angle(horizon, t[5], false),
            },
        ];
        for i in 0..6 {
            if out[i].is_finite() {
                t[i] = out[i] / 24.0;
            }
        }
    }
    if let Isha::After(min) = meth.isha {
        out[5] = out[4] + min / 60.0;
    }
    let shift = p.tz - p.lon / 15.0;
    for i in 0..6 {
        out[i] += shift + offsets[i] / 60.0;
    }
    out
}

// ---------- settings and the countdown ----------

/// The settings file written on first run (`%APPDATA%\WinRust\adhan.txt`). Batna by default.
pub(crate) const TEMPLATE: &str = "\
# WinRust prayer times (adhan). Edit and save: the bar picks the change up within a second.
# enabled      on | off
enabled = on
# Your place. Batna, Algeria. Find yours on a map: latitude north is +, longitude east is +.
latitude = 35.5559
longitude = 6.1741
# metres above sea level (0 = ignore). Batna is about 1020; it moves sunrise / sunset by a few minutes.
elevation = 0
# algeria (Ministry of Religious Affairs, 18 / 17) | mwl | egypt | karachi | isna | makkah | france
method = algeria
# shafii (Shafi'i, Maliki, Hanbali) | hanafi
asr = shafii
# minutes added to each time, to match your mosque's calendar: fajr, sunrise, dhuhr, asr, maghrib, isha
offsets = 0, 0, 0, 0, 0, 0
# the pill turns to the accent colour this many minutes before the adhan (0 = only at the adhan)
remind = 5
# play a sound at the adhan: on | off. Put your own adhan.wav (and adhan-fajr.wav) next to this file.
sound = on
# also count down to sunrise: on | off
sunrise = off
# 24 | 12
clock = 24
# en | ar | fr
names = en
";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cfg {
    pub enabled: bool,
    pub lat: f64,
    pub lon: f64,
    pub elevation: f64,
    pub method: Method,
    pub asr: f64,
    pub offsets: [f64; 6],
    pub remind: i32,
    pub sound: bool,
    pub sunrise: bool,
    pub h12: bool,
    pub names: usize, // 0 en, 1 ar, 2 fr
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { enabled: true, lat: 35.5559, lon: 6.1741, elevation: 0.0, method: method("algeria").unwrap(), asr: 1.0, offsets: [0.0; 6], remind: 5, sound: true, sunrise: false, h12: false, names: 0 }
    }
}

impl Cfg {
    /// Unknown keys and unreadable values are ignored: a typo never leaves the bar without the default for that line.
    pub(crate) fn parse(text: &str) -> Cfg {
        let mut c = Cfg::default();
        let on = |v: &str| matches!(v.to_lowercase().as_str(), "on" | "yes" | "true" | "1");
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim().to_lowercase(), v.split('#').next().unwrap_or("").trim());
            let num = || v.replace(',', ".").parse::<f64>().ok();
            match k.as_str() {
                "enabled" => c.enabled = on(v),
                "latitude" | "lat" => if let Some(x) = num().filter(|x| (-90.0..=90.0).contains(x)) { c.lat = x },
                "longitude" | "lon" => if let Some(x) = num().filter(|x| (-180.0..=180.0).contains(x)) { c.lon = x },
                "elevation" => if let Some(x) = num().filter(|x| (0.0..=9000.0).contains(x)) { c.elevation = x },
                "method" => if let Some(m) = method(v) { c.method = m },
                "asr" => c.asr = if v.eq_ignore_ascii_case("hanafi") { 2.0 } else { 1.0 },
                "offsets" => {
                    let o: Vec<f64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    if o.len() == 6 && o.iter().all(|x| x.abs() <= 60.0) {
                        c.offsets.copy_from_slice(&o);
                    }
                }
                "remind" => if let Some(x) = num().filter(|x| (0.0..=120.0).contains(x)) { c.remind = x as i32 },
                "sound" => c.sound = on(v),
                "sunrise" => c.sunrise = on(v),
                "clock" => c.h12 = v == "12",
                "names" => c.names = match v.to_lowercase().as_str() { "ar" => 1, "fr" => 2, _ => 0 },
                _ => {}
            }
        }
        c
    }
}

const NAMES: [[&str; 6]; 3] = [
    ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"],
    ["الفجر", "الشروق", "الظهر", "العصر", "المغرب", "العشاء"],
    ["Fajr", "Lever", "Dohr", "Asr", "Maghreb", "Icha"],
];

/// What the bar shows now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    pub text: String,
    /// Accent colour: the reminder time before an adhan, and the minute after it.
    pub hot: bool,
    /// The prayer whose adhan time began within the last minute.
    pub adhan: Option<usize>,
}

/// A time of day in whole seconds, rounded to the minute like the timetables.
fn secs(h: f64) -> Option<i64> {
    h.is_finite().then(|| (fix(h, 24.0) * 60.0).round() as i64 * 60)
}

fn clock(h: f64, h12: bool) -> String {
    if !h12 {
        return hm(h);
    }
    let m = secs(h).unwrap_or(0) / 60 % 1440;
    format!("{}:{:02} {}", if m / 60 % 12 == 0 { 12 } else { m / 60 % 12 }, m % 60, if m / 60 < 12 { "AM" } else { "PM" })
}

/// "1h23" over an hour, "23 min" under it, "4:32" in the last five minutes.
pub(crate) fn countdown(left: i64) -> String {
    match left {
        l if l >= 3600 => format!("{}h{:02}", l / 3600, l / 60 % 60),
        l if l >= 300 => format!("{} min", (l + 59) / 60),
        l => format!("{}:{:02}", l / 60, l % 60),
    }
}

/// The next prayer after `now` (seconds into the day) from today's times, else tomorrow's first; or the one whose time has just
/// come. None when no time exists at all (a polar night).
pub(crate) fn plan(today: &Day, tomorrow: &Day, now: i64, cfg: &Cfg) -> Option<Plan> {
    let shown = |i: usize| i != 1 || cfg.sunrise;
    let name = |i: usize| NAMES[cfg.names.min(2)][i];
    // the adhan of the last minute
    let now_word = ["now", "الآن", "maintenant"][cfg.names.min(2)];
    for i in (0..6).filter(|&i| shown(i)) {
        if secs(today[i]).is_some_and(|t| now >= t && now < t + 60) {
            return Some(Plan { text: format!("{} {} · {now_word}", name(i), clock(today[i], cfg.h12)), hot: true, adhan: Some(i) });
        }
    }
    let upcoming = (0..6).filter(|&i| shown(i)).filter_map(|i| secs(today[i]).filter(|&t| t > now).map(|t| (t, i, today[i])));
    let next = upcoming.min_by_key(|x| x.0).or_else(|| (0..6).filter(|&i| shown(i)).filter_map(|i| secs(tomorrow[i]).map(|t| (t + 86400, i, tomorrow[i]))).min_by_key(|x| x.0))?;
    let left = next.0 - now;
    Some(Plan { text: format!("{} {} · {}", name(next.1), clock(next.2, cfg.h12), countdown(left)), hot: left <= cfg.remind as i64 * 60, adhan: None })
}

/// The date after (y, m, d).
pub(crate) fn next_day(y: i32, m: i32, d: i32) -> (i32, i32, i32) {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if d < days { (y, m, d + 1) } else if m < 12 { (y, m + 1, 1) } else { (y + 1, 1, 1) }
}

/// "16:22" for hours of the day, "--:--" for NaN. Rounded to the nearest minute, the way timetables are printed.
pub(crate) fn hm(h: f64) -> String {
    if !h.is_finite() {
        return "--:--".into();
    }
    let m = (fix(h, 24.0) * 60.0).round() as i32 % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATNA: Place = Place { lat: 35.5559, lon: 6.1741, elevation: 0.0, tz: 1.0 };

    fn minutes(s: &str) -> i32 {
        let (h, m) = s.split_once(':').unwrap();
        h.parse::<i32>().unwrap() * 60 + m.parse::<i32>().unwrap()
    }

    /// Batna, Algerian Ministry method (18 / 17), against timetables published for those dates.
    fn check(y: i32, m: i32, d: i32, want: [&str; 6], tol: i32) {
        let got = times(y, m, d, &BATNA, &method("algeria").unwrap(), 1.0, &[0.0; 6]);
        for i in 0..6 {
            let diff = (minutes(&hm(got[i])) - minutes(want[i])).abs();
            assert!(diff <= tol, "{y}-{m}-{d} prayer {i}: got {} want {} ({} min off)", hm(got[i]), want[i], diff);
        }
    }

    #[test]
    fn batna_august() {
        check(2026, 8, 19, ["04:25", "05:58", "12:39", "16:22", "19:20", "20:46"], 2);
    }

    #[test]
    fn batna_may() {
        check(2026, 5, 1, ["04:11", "05:45", "12:33", "16:17", "19:21", "20:49"], 2);
    }

    #[test]
    fn julian_date_of_the_j2000_epoch() {
        assert_eq!(julian(2000, 1, 1), 2451544.5);
    }

    #[test]
    fn formatting() {
        assert_eq!(hm(16.0 + 22.0 / 60.0), "16:22");
        assert_eq!(hm(f64::NAN), "--:--");
        assert_eq!(hm(23.999), "00:00");
    }

    #[test]
    fn order_is_fajr_sunrise_dhuhr_asr_maghrib_isha() {
        let t = times(2026, 12, 7, &BATNA, &method("algeria").unwrap(), 1.0, &[0.0; 6]);
        assert!(t.windows(2).all(|w| w[0] < w[1]), "{t:?}");
    }

    #[test]
    fn midnight_sun_gives_nan_not_a_wrong_time() {
        let oslo = Place { lat: 69.6, lon: 18.9, elevation: 0.0, tz: 2.0 };
        let t = times(2026, 6, 21, &oslo, &method("mwl").unwrap(), 1.0, &[0.0; 6]);
        assert!(t[0].is_nan() && t[5].is_nan());
    }

    fn day() -> Day { [5.0, 6.5, 12.5, 15.0, 17.5, 19.0] } // 05:00 06:30 12:30 15:00 17:30 19:00

    #[test]
    fn counts_down_to_the_next_prayer() {
        let c = Cfg::default();
        let p = plan(&day(), &day(), 11 * 3600, &c).unwrap();
        assert_eq!(p.text, "Dhuhr 12:30 · 1h30");
        assert!(!p.hot && p.adhan.is_none());
    }

    #[test]
    fn after_isha_the_next_is_tomorrows_fajr() {
        let p = plan(&day(), &day(), 22 * 3600, &Cfg::default()).unwrap();
        assert_eq!(p.text, "Fajr 05:00 · 7h00");
    }

    #[test]
    fn reminder_window_turns_hot_and_the_last_minutes_show_seconds() {
        let p = plan(&day(), &day(), 12 * 3600 + 30 * 60 - 272, &Cfg::default()).unwrap();
        assert_eq!(p.text, "Dhuhr 12:30 · 4:32");
        assert!(p.hot);
        let q = plan(&day(), &day(), 12 * 3600 + 30 * 60 - 20 * 60, &Cfg::default()).unwrap();
        assert_eq!(q.text, "Dhuhr 12:30 · 20 min");
        assert!(!q.hot);
    }

    #[test]
    fn the_minute_of_the_adhan_fires_once_per_prayer_and_shows_now() {
        let c = Cfg::default();
        let at = 12 * 3600 + 30 * 60;
        assert_eq!(plan(&day(), &day(), at, &c).unwrap().adhan, Some(2));
        assert_eq!(plan(&day(), &day(), at + 59, &c).unwrap().adhan, Some(2));
        assert_eq!(plan(&day(), &day(), at + 60, &c).unwrap().adhan, None);
        assert_eq!(plan(&day(), &day(), at, &c).unwrap().text, "Dhuhr 12:30 · now");
    }

    #[test]
    fn sunrise_is_skipped_unless_asked_for() {
        let mut c = Cfg::default();
        assert_eq!(plan(&day(), &day(), 5 * 3600 + 3600, &c).unwrap().text, "Dhuhr 12:30 · 6h30");
        c.sunrise = true;
        assert_eq!(plan(&day(), &day(), 5 * 3600 + 3600, &c).unwrap().text, "Sunrise 06:30 · 30 min");
    }

    #[test]
    fn twelve_hour_clock_and_arabic_names() {
        let mut c = Cfg::default();
        c.h12 = true;
        c.names = 1;
        assert_eq!(plan(&day(), &day(), 14 * 3600, &c).unwrap().text, "العصر 3:00 PM · 1h00");
        assert_eq!(clock(0.5, true), "12:30 AM");
    }

    #[test]
    fn a_polar_day_without_times_shows_nothing() {
        assert!(plan(&[f64::NAN; 6], &[f64::NAN; 6], 0, &Cfg::default()).is_none());
    }

    #[test]
    fn settings_parse_and_bad_lines_keep_the_default() {
        let c = Cfg::parse("# c\nlatitude = 36,7 # Algiers\nlongitude = abc\nmethod = egypt\nasr = hanafi\noffsets = 1, 2, 3, 4, 5, 6\nremind = 10\nsound = off\nclock = 12\nnames = fr\nnonsense\n");
        assert_eq!((c.lat, c.lon), (36.7, Cfg::default().lon));
        assert_eq!(c.method, method("egypt").unwrap());
        assert_eq!((c.asr, c.offsets[5], c.remind, c.sound, c.h12, c.names), (2.0, 6.0, 10, false, true, 2));
        assert_eq!(Cfg::parse("offsets = 1, 2\nlatitude = 99").offsets, [0.0; 6]);
        assert_eq!(Cfg::parse(TEMPLATE), Cfg::default(), "the written template is the default");
    }

    #[test]
    fn next_day_crosses_month_and_year_ends() {
        assert_eq!(next_day(2026, 12, 31), (2027, 1, 1));
        assert_eq!(next_day(2026, 2, 28), (2026, 3, 1));
        assert_eq!(next_day(2028, 2, 28), (2028, 2, 29));
        assert_eq!(next_day(2100, 2, 28), (2100, 3, 1));
        assert_eq!(next_day(2026, 12, 7), (2026, 12, 8));
    }
}
