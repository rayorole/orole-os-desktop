//! Times that Go writes as RFC 3339 text.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A moment, to the nanosecond. The default is Go's zero time: not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Time {
    secs: i64,
    nanos: u32,
}

const DAY: i64 = 86_400;

impl Time {
    pub fn unix_ms(self) -> i64 {
        self.secs * 1000 + i64::from(self.nanos / 1_000_000)
    }

    pub fn is_unset(self) -> bool {
        self == Self::default()
    }

    fn parse(text: &str) -> Option<Self> {
        let (date_time, rest) = text.split_at_checked(19)?;
        let b = date_time.as_bytes();
        if [b[4], b[7], b[10], b[13], b[16]] != *b"--T::" {
            return None;
        }
        let n = |from: usize, to: usize| digits(date_time.get(from..to)?);
        let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
        let (hour, minute, second) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
        let days = days(year, month, day);
        // A day that does not exist comes back as another one.
        if date(days) != (year, month, day) || hour > 23 || minute > 59 || second > 59 {
            return None;
        }

        let (nanos, zone) = match rest.strip_prefix('.') {
            Some(rest) => {
                let (fraction, zone) = rest.split_at(rest.find(['Z', '+', '-'])?);
                if !(1..=9).contains(&fraction.len()) {
                    return None;
                }
                (digits(&format!("{fraction:0<9}"))?, zone)
            }
            None => (0, rest),
        };
        let offset = match zone.as_bytes() {
            b"Z" => 0,
            [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
                let offset = digits(zone.get(1..3)?)? * 3600 + digits(zone.get(4..6)?)? * 60;
                if *sign == b'+' { offset } else { -offset }
            }
            _ => return None,
        };
        let secs = days * DAY + hour * 3600 + minute * 60 + second - offset;
        Some(Self { secs, nanos: u32::try_from(nanos).ok()? })
    }
}

impl Default for Time {
    fn default() -> Self {
        Self { secs: days(1, 1, 1) * DAY, nanos: 0 }
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = date(self.secs.div_euclid(DAY));
        let second = self.secs.rem_euclid(DAY);
        let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
        write!(f, "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")?;
        if self.nanos > 0 {
            write!(f, ".{}", format!("{:09}", self.nanos).trim_end_matches('0'))?;
        }
        f.write_str("Z")
    }
}

impl From<Time> for String {
    fn from(time: Time) -> Self {
        time.to_string()
    }
}

impl TryFrom<String> for Time {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("{text:?} is not a time"))
    }
}

fn digits(text: &str) -> Option<i64> {
    text.bytes().try_fold(0, |n, b| b.is_ascii_digit().then(|| n * 10 + i64::from(b - b'0')))
}

// Both count in years that start in March, so that the leap day comes last.

/// Days since 1970-01-01.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    year * 365 + leap_days + (month * 153 + 2) / 5 + day - 719_469
}

/// The year, month and day of a number of days since 1970-01-01.
fn date(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (year * 365 + year / 4 - year / 100);
    let month = (day * 5 + 2) / 153;
    let day = day - (month * 153 + 2) / 5 + 1;
    let year = era * 400 + year;
    if month < 10 { (year, month + 3, day) } else { (year + 1, month - 9, day) }
}
