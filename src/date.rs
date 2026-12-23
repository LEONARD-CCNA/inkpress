//! Calendar dates, just enough of them for a blog.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn days_in(year: u16, month: u8) -> u8 {
    match month {
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    /// Today, in UTC.
    pub fn today() -> Date {
        let mut left = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) as u32;
        let mut d = Date { year: 1970, month: 1, day: 1 };
        loop {
            let len = u32::from(days_in(d.year, d.month));
            if left < len {
                d.day = left as u8 + 1;
                return d;
            }
            left -= len;
            if d.month == 12 { (d.year, d.month) = (d.year + 1, 1) } else { d.month += 1 }
        }
    }

    /// "23 December 2026"
    pub fn long(&self) -> String {
        format!("{} {} {}", self.day, MONTHS[usize::from(self.month) - 1], self.year)
    }

    /// The form RSS wants: "Wed, 23 Dec 2026 00:00:00 +0000"
    pub fn rss(&self) -> String {
        // Sakamoto's method for the day of the week.
        const T: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = if self.month < 3 { self.year - 1 } else { self.year };
        let w = (y + y / 4 - y / 100 + y / 400 + T[usize::from(self.month) - 1] + u16::from(self.day)) % 7;
        format!("{}, {:02} {} {} 00:00:00 +0000", DAYS[usize::from(w)], self.day, &MONTHS[usize::from(self.month) - 1][..3], self.year)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for Date {
    type Err = String;
    fn from_str(s: &str) -> Result<Date, String> {
        let parse = || {
            let mut p = s.split('-');
            let d = Date { year: p.next()?.parse().ok()?, month: p.next()?.parse().ok()?, day: p.next()?.parse().ok()? };
            let real = p.next().is_none() && d.year >= 1900 && (1..=12).contains(&d.month) && d.day >= 1 && d.day <= days_in(d.year, d.month);
            real.then_some(d)
        };
        parse().ok_or_else(|| format!("{s:?} is not a date; write it like 2026-12-23"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        for (s, rss) in [("2026-12-23", "Wed, 23 Dec 2026"), ("2024-02-29", "Thu, 29 Feb 2024"), ("2000-01-01", "Sat, 01 Jan 2000")] {
            let d: Date = s.parse().unwrap();
            assert_eq!((d.to_string().as_str(), d.rss()), (s, format!("{rss} 00:00:00 +0000")));
        }
        assert_eq!("2026-1-5".parse::<Date>().unwrap().long(), "5 January 2026");
    }

    #[test]
    fn refuses_days_that_never_were() {
        for s in ["2026-02-29", "2100-02-29", "2026-13-01", "2026-00-10", "2026-04-31", "2026-4", "yesterday", "", "2026-01-01-01"] {
            assert!(s.parse::<Date>().is_err(), "{s}");
        }
    }

    #[test]
    fn today_is_recent() {
        assert!(Date::today() > "2026-01-01".parse().unwrap());
    }
}
