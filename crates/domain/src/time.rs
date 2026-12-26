
/// Epoch milliseconds, UTC.
pub type Ms = i64;
pub const SECOND: Ms = 1_000;
pub const MINUTE: Ms = 60 * SECOND;
pub const HOUR: Ms = 60 * MINUTE;
pub const DAY: Ms = 24 * HOUR;

dto_enum! {
    /// Bar length.
    pub enum Tf { M1, M5, M15, M30, H1, H4, D1 }

    /// Where a wall-clock time was written. `BrokerNyClose` is the usual MetaTrader server time: seven hours
    /// ahead of New York all year, so the trading day ends at midnight.
    #[serde(rename_all = "snake_case")]
    pub enum Zone { Utc, NewYork, Chicago, London, Tokyo, Sydney, BrokerNyClose }

    #[serde(rename_all = "snake_case")]
    pub enum SessionName { Asia, London, NewYork, LondonNewYork, OffHours, Closed }
}

impl Tf {
    pub const ALL: [Tf; 7] = [Tf::M1, Tf::M5, Tf::M15, Tf::M30, Tf::H1, Tf::H4, Tf::D1];

    pub const fn minutes(self) -> i64 {
        match self {
            Tf::M1 => 1,
            Tf::M5 => 5,
            Tf::M15 => 15,
            Tf::M30 => 30,
            Tf::H1 => 60,
            Tf::H4 => 240,
            Tf::D1 => 1440,
        }
    }
    pub const fn ms(self) -> Ms {
        self.minutes() * MINUTE
    }
    pub fn from_minutes(m: i64) -> Option<Tf> {
        Tf::ALL.into_iter().find(|t| t.minutes() == m)
    }
    pub const fn label(self) -> &'static str {
        match self {
            Tf::M1 => "1 min",
            Tf::M5 => "5 min",
            Tf::M15 => "15 min",
            Tf::M30 => "30 min",
            Tf::H1 => "1 hour",
            Tf::H4 => "4 hours",
            Tf::D1 => "1 day",
        }
    }
    /// Open time of the bar that contains `t`. Intraday bars align to the trading day, which starts at
    /// 17:00 New York, so 4-hour and daily bars match a New York close chart.
    pub fn open_of(self, t: Ms) -> Ms {
        if self.minutes() <= 60 {
            return t.div_euclid(self.ms()) * self.ms();
        }
        let day = trading_day_start(t);
        day + (t - day).div_euclid(self.ms()) * self.ms()
    }
}

/// Calendar date in the proleptic Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

/// Days since 1970-01-01.
pub fn days_from_civil(date: Date) -> i64 {
    let y = date.y as i64 - i64::from(date.m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (date.m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + date.d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> Date {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date { y: (yoe + era * 400 + i64::from(m <= 2)) as i32, m, d }
}

/// UTC milliseconds for a UTC wall-clock time.
pub fn utc(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> Ms {
    days_from_civil(Date { y, m, d }) * DAY + hh as i64 * HOUR + mm as i64 * MINUTE
}

/// 0 is Sunday, 6 is Saturday.
pub fn weekday(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

fn nth_sunday(y: i32, m: u32, n: u32) -> i64 {
    let first = days_from_civil(Date { y, m, d: 1 });
    first + ((7 - weekday(first)) % 7) as i64 + 7 * (n as i64 - 1)
}

fn last_sunday(y: i32, m: u32) -> i64 {
    let last = days_from_civil(if m == 12 { Date { y: y + 1, m: 1, d: 1 } } else { Date { y, m: m + 1, d: 1 } }) - 1;
    last - weekday(last) as i64
}

fn us_dst(t: Ms, standard_offset: Ms) -> bool {
    let y = civil_from_days((t + standard_offset).div_euclid(DAY)).y;
    let start = nth_sunday(y, 3, 2) * DAY + 2 * HOUR - standard_offset;
    let end = nth_sunday(y, 11, 1) * DAY + 2 * HOUR - (standard_offset + HOUR);
    (start..end).contains(&t)
}

impl Zone {
    /// What to add to UTC to get this zone's wall clock at instant `t`. Rules in force since 2007.
    pub fn offset(self, t: Ms) -> Ms {
        match self {
            Zone::Utc => 0,
            Zone::NewYork => -5 * HOUR + if us_dst(t, -5 * HOUR) { HOUR } else { 0 },
            Zone::Chicago => -6 * HOUR + if us_dst(t, -6 * HOUR) { HOUR } else { 0 },
            Zone::BrokerNyClose => Zone::NewYork.offset(t) + 7 * HOUR,
            Zone::London => {
                let y = civil_from_days(t.div_euclid(DAY)).y;
                let start = last_sunday(y, 3) * DAY + HOUR;
                let end = last_sunday(y, 10) * DAY + HOUR;
                if (start..end).contains(&t) { HOUR } else { 0 }
            }
            Zone::Tokyo => 9 * HOUR,
            Zone::Sydney => {
                let y = civil_from_days((t + 10 * HOUR).div_euclid(DAY)).y;
                let end = nth_sunday(y, 4, 1) * DAY + 2 * HOUR - 10 * HOUR;
                let start = nth_sunday(y, 10, 1) * DAY + 2 * HOUR - 10 * HOUR;
                if (end..start).contains(&t) { 10 * HOUR } else { 11 * HOUR }
            }
        }
    }

    /// Wall clock (as milliseconds since the epoch, read as if it were UTC) for an instant.
    pub fn to_local(self, t: Ms) -> Ms {
        t + self.offset(t)
    }

    /// Instant for a wall-clock time. A time that happens twice maps to its first occurrence; a time that is
    /// skipped maps to the instant just after the gap.
    pub fn from_local(self, local: Ms) -> Ms {
        let candidates = [local - self.offset(local - 12 * HOUR), local - self.offset(local + 12 * HOUR)];
        let mut best: Option<Ms> = None;
        for c in candidates {
            if self.to_local(c) == local {
                best = Some(best.map_or(c, |b| b.min(c)));
            }
        }
        best.unwrap_or_else(|| candidates[0].max(candidates[1]))
    }
}

/// Start (17:00 New York, as an instant) of the trading day that contains `t`.
pub fn trading_day_start(t: Ms) -> Ms {
    let local = Zone::NewYork.to_local(t);
    let day = (local - 17 * HOUR).div_euclid(DAY);
    Zone::NewYork.from_local(day * DAY + 17 * HOUR)
}

/// The date a trading day is named after: the calendar date on which it ends in New York.
pub fn trading_date(t: Ms) -> Date {
    let local = Zone::NewYork.to_local(t);
    civil_from_days((local - 17 * HOUR).div_euclid(DAY) + 1)
}

/// `2026-03-09`.
pub fn iso_date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.y, d.m, d.d)
}

/// `2026-03-09 13:30` in UTC.
pub fn iso_minute(t: Ms) -> String {
    let d = civil_from_days(t.div_euclid(DAY));
    let r = t.rem_euclid(DAY);
    format!("{} {:02}:{:02}", iso_date(d), r / HOUR, r % HOUR / MINUTE)
}

/// Which session an instant falls in. Tokyo 09:00 to 18:00, London 08:00 to 16:30 and New York 08:00 to 17:00,
/// each on its own clock, so daylight-saving shifts are handled. Weekends are `Closed`.
pub fn session_at(t: Ms) -> SessionName {
    let ny = Zone::NewYork.to_local(t);
    let (wd, tod) = (weekday(ny.div_euclid(DAY)), ny.rem_euclid(DAY));
    let closed = wd == 6 || (wd == 5 && tod >= 17 * HOUR) || (wd == 0 && tod < 18 * HOUR);
    if closed {
        return SessionName::Closed;
    }
    let within = |z: Zone, from: Ms, to: Ms| {
        let l = z.to_local(t);
        let d = weekday(l.div_euclid(DAY));
        (1..=5).contains(&d) && (from..to).contains(&l.rem_euclid(DAY))
    };
    let london = within(Zone::London, 8 * HOUR, 16 * HOUR + 30 * MINUTE);
    let new_york = within(Zone::NewYork, 8 * HOUR, 17 * HOUR);
    match (london, new_york) {
        (true, true) => SessionName::LondonNewYork,
        (true, false) => SessionName::London,
        (false, true) => SessionName::NewYork,
        _ if within(Zone::Tokyo, 9 * HOUR, 18 * HOUR) => SessionName::Asia,
        _ => SessionName::OffHours,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip_and_weekdays() {
        for days in (-200_000..200_000).step_by(37) {
            assert_eq!(days_from_civil(civil_from_days(days)), days);
        }
        assert_eq!(weekday(days_from_civil(Date { y: 2026, m: 12, d: 25 })), 5);
        assert_eq!(iso_minute(utc(2026, 3, 9, 13, 30)), "2026-03-09 13:30");
    }

    #[test]
    fn daylight_saving_boundaries() {
        // New York springs forward on 8 March 2026 at 07:00 UTC and falls back on 1 November at 06:00 UTC.
        assert_eq!(Zone::NewYork.offset(utc(2026, 3, 8, 6, 59)), -5 * HOUR);
        assert_eq!(Zone::NewYork.offset(utc(2026, 3, 8, 7, 0)), -4 * HOUR);
        assert_eq!(Zone::NewYork.offset(utc(2026, 11, 1, 5, 59)), -4 * HOUR);
        assert_eq!(Zone::NewYork.offset(utc(2026, 11, 1, 6, 0)), -5 * HOUR);
        // London changes on 29 March and 25 October 2026 at 01:00 UTC.
        assert_eq!(Zone::London.offset(utc(2026, 3, 29, 0, 59)), 0);
        assert_eq!(Zone::London.offset(utc(2026, 3, 29, 1, 0)), HOUR);
        assert_eq!(Zone::London.offset(utc(2026, 10, 25, 1, 0)), 0);
        // Sydney is on summer time in January and standard time in July.
        assert_eq!(Zone::Sydney.offset(utc(2026, 1, 15, 0, 0)), 11 * HOUR);
        assert_eq!(Zone::Sydney.offset(utc(2026, 7, 15, 0, 0)), 10 * HOUR);
    }

    #[test]
    fn local_round_trip_all_zones() {
        for z in [Zone::NewYork, Zone::Chicago, Zone::London, Zone::Tokyo, Zone::Sydney, Zone::BrokerNyClose] {
            for h in (0..24 * 400).step_by(5) {
                let t = utc(2026, 1, 1, 0, 0) + h * HOUR;
                let back = z.from_local(z.to_local(t));
                assert!(back == t || t - back == HOUR, "{z:?} {}", iso_minute(t));
            }
        }
    }

    #[test]
    fn trading_day_rolls_at_five_pm_new_york() {
        let monday = utc(2026, 6, 15, 20, 59); // 16:59 New York
        assert_eq!(iso_date(trading_date(monday)), "2026-06-15");
        assert_eq!(iso_date(trading_date(monday + MINUTE)), "2026-06-16");
        assert_eq!(Tf::D1.open_of(monday), utc(2026, 6, 14, 21, 0));
        assert_eq!(Tf::H4.open_of(utc(2026, 6, 15, 3, 10)), utc(2026, 6, 15, 1, 0));
        assert_eq!(Tf::M15.open_of(utc(2026, 6, 15, 3, 14)), utc(2026, 6, 15, 3, 0));
    }

    #[test]
    fn sessions_follow_their_own_clocks() {
        assert_eq!(session_at(utc(2026, 6, 15, 13, 0)), SessionName::LondonNewYork);
        assert_eq!(session_at(utc(2026, 6, 15, 8, 0)), SessionName::London);
        assert_eq!(session_at(utc(2026, 6, 15, 18, 0)), SessionName::NewYork);
        assert_eq!(session_at(utc(2026, 6, 16, 2, 0)), SessionName::Asia);
        assert_eq!(session_at(utc(2026, 6, 13, 12, 0)), SessionName::Closed);
        assert_eq!(session_at(utc(2026, 6, 12, 21, 0)), SessionName::Closed);
        // The week the US has changed clocks and Europe has not: New York opens an hour earlier in UTC.
        assert_eq!(session_at(utc(2026, 3, 10, 12, 0)), SessionName::LondonNewYork);
        assert_eq!(session_at(utc(2026, 3, 3, 12, 0)), SessionName::London);
    }
}
