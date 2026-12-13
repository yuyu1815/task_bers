#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}
impl Date {
    pub fn now() -> Self {
        // SAFETY: localtime_r initializes the caller's buffer on success.
        unsafe {
            let time = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&time, &mut t).is_null() {
                return Self::default();
            }
            Self {
                year: t.tm_year + 1900,
                month: t.tm_mon + 1,
                day: t.tm_mday,
                hour: t.tm_hour,
                minute: t.tm_min,
                second: t.tm_sec,
            }
        }
    }
    pub fn clock(self, seconds: bool) -> String {
        let mut s = format!("{:02}:{:02}", self.hour, self.minute);
        if seconds {
            s.push_str(&format!(":{:02}", self.second))
        }
        s
    }
    pub fn date(self) -> String {
        format!("{}/{:02}/{:02}", self.year, self.month, self.day)
    }
    pub fn month(self, offset: i32) -> (i32, i32) {
        let n = self.month - 1 + offset;
        (self.year + n.div_euclid(12), n.rem_euclid(12) + 1)
    }
}
pub fn days(y: i32, m: i32) -> i32 {
    match m {
        2 if y % 400 == 0 || (y % 4 == 0 && y % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
pub fn first(y: i32, m: i32) -> i32 {
    let n = y - i32::from(m < 3);
    (n + n / 4 - n / 100 + n / 400 + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][(m - 1) as usize] + 1)
        .rem_euclid(7)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(days(2000, 2), 29);
        assert_eq!(days(2100, 2), 28);
        assert_eq!(first(2026, 12), 2);
        assert_eq!(
            Date {
                year: 2026,
                month: 1,
                ..Date::default()
            }
            .month(-2),
            (2025, 11)
        );
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Level {
    #[default]
    Days,
    Months,
    Years,
}
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Calendar {
    pub offset: i32,
    pub level: Level,
    pub selection: Option<(i32, i32, i32)>,
}
impl Calendar {
    pub fn page(&mut self, n: i32) {
        let stride = match self.level {
            Level::Days => 1,
            Level::Months => 12,
            Level::Years => 120,
        };
        self.offset = (self.offset + n * stride).clamp(-1200, 1200);
    }
    pub fn zoom_out(&mut self) {
        self.level = match self.level {
            Level::Days => Level::Months,
            _ => Level::Years,
        };
    }
    pub fn pick(&mut self, now: Date, year: i32, month: i32, day: i32) {
        self.offset = ((year - now.year) * 12 + month - now.month).clamp(-1200, 1200);
        self.level = match self.level {
            Level::Years => Level::Months,
            Level::Months => Level::Days,
            Level::Days => {
                self.selection = Some((year, month, day.clamp(1, days(year, month))));
                Level::Days
            }
        };
    }
    pub fn day_at(self, now: Date, index: i32) -> (i32, i32, i32) {
        let (y, m) = now.month(self.offset);
        let d = index - first(y, m) + 1;
        if d < 1 {
            let (year, month) = now.month(self.offset - 1);
            (year, month, days(year, month) + d)
        } else if d > days(y, m) {
            let (year, month) = now.month(self.offset + 1);
            (year, month, d - days(y, m))
        } else {
            (y, m, d)
        }
    }
}
pub fn weekday(year: i32, month: i32, day: i32) -> &'static str {
    ["日", "月", "火", "水", "木", "金", "土"]
        [(first(year, month) + day - 1).rem_euclid(7) as usize]
}
#[test]
fn calendar_selection_and_zoom() {
    let now = Date {
        year: 2024,
        month: 2,
        day: 29,
        ..Default::default()
    };
    let mut c = Calendar::default();
    assert_eq!(c.day_at(now, 0), (2024, 1, 28));
    assert_eq!(c.day_at(now, 33), (2024, 3, 1));
    assert_eq!(weekday(2024, 2, 29), "木");
    c.zoom_out();
    c.page(1);
    assert_eq!(now.month(c.offset), (2025, 2));
    c.zoom_out();
    c.page(-1);
    assert_eq!(now.month(c.offset), (2015, 2));
    c.pick(now, 2026, 1, 1);
    assert_eq!(c.level, Level::Months);
    c.pick(now, 2026, 12, 1);
    assert_eq!(c.level, Level::Days);
    c.pick(now, 2026, 12, 13);
    assert_eq!(c.selection, Some((2026, 12, 13)));
    assert_eq!(c.day_at(now, 41), (2027, 1, 9));
}
