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
