use serde_json::{json, Value};
use windows_sys::Win32::Foundation::SYSTEMTIME;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Format(pub [usize; 10]);

pub const MAX: [usize; 10] = [2, 2, 2, 2, 2, 1, 1, 1, 1, 1];
const KEYS: [&str; 10] = ["order", "month", "dateSeparator", "year", "weekday",
    "clock", "timeSeparator", "precision", "zone", "padding"];

impl Default for Format {
    fn default() -> Self { Self([0, 0, 0, 0, 0, 0, 1, 0, 0, 0]) }
}

impl Format {
    pub fn load(value: &Value) -> Self {
        let mut fields = Self::default().0;
        for i in 0..fields.len() {
            fields[i] = value[KEYS[i]].as_u64().unwrap_or(fields[i] as u64).min(MAX[i] as u64) as usize;
        }
        Self(fields)
    }

    pub fn to_json(self) -> Value {
        let mut value = json!({});
        for i in 0..self.0.len() { value[KEYS[i]] = json!(self.0[i]); }
        value
    }

    pub fn utc(self) -> bool { self.0[8] == 1 }

    pub fn render(self, t: &SYSTEMTIME) -> String {
        let [order, month_style, separator, year_style, weekday, clock, time_sep, precision, zone, padding] = self.0;
        let months = ["January", "February", "March", "April", "May", "June", "July", "August",
            "September", "October", "November", "December"];
        let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        let number = |n: u16| if padding == 1 { format!("{n:02}") } else { n.to_string() };
        let day = number(t.wDay);
        let month_name = months.get(t.wMonth.saturating_sub(1) as usize).unwrap_or(&"");
        let month = match month_style {
            0 => (*month_name).to_string(),
            1 => month_name.chars().take(3).collect(),
            _ => number(t.wMonth),
        };
        let year = match year_style {
            0 => Some(t.wYear.to_string()),
            1 => Some(format!("{:02}", t.wYear % 100)),
            _ => None,
        };
        let parts = match order {
            1 => [Some(month), Some(day), year],
            2 => [year, Some(month), Some(day)],
            _ => [Some(day), Some(month), year],
        };
        let join = if month_style == 2 { ["/", ".", "-"][separator] } else { " " };
        let date = parts.into_iter().flatten().collect::<Vec<_>>().join(join);
        let prefix = match weekday {
            0 => format!("{}, ", days.get(t.wDayOfWeek as usize).unwrap_or(&"")),
            1 => format!("{}, ", days.get(t.wDayOfWeek as usize).unwrap_or(&"").chars().take(3).collect::<String>()),
            _ => String::new(),
        };
        let hour = if clock == 1 { match t.wHour % 12 { 0 => 12, h => h } } else { t.wHour };
        let sep = if time_sep == 0 { "." } else { ":" };
        let mut time = format!("{hour:02}{sep}{:02}", t.wMinute);
        if precision == 1 { time.push_str(&format!("{sep}{:02}", t.wSecond)); }
        if clock == 1 { time.push_str(if t.wHour < 12 { " AM" } else { " PM" }); }
        if zone == 1 { time.push_str(" UTC"); }
        format!("{prefix}{date} · {time}")
    }

    pub fn example(self) -> String {
        let t = SYSTEMTIME { wYear: 2027, wMonth: 1, wDayOfWeek: 5, wDay: 1,
            wHour: 0, wMinute: 0, wSecond: 30, wMilliseconds: 0 };
        self.render(&t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midnight_and_noon() {
        let mut format = Format::default();
        assert_eq!(format.example(), "Friday, 1 January 2027 · 00:00");
        format.0[5] = 1;
        format.0[6] = 1;
        format.0[7] = 1;
        assert!(format.example().ends_with("12:00:30 AM"));
        let t = SYSTEMTIME { wYear: 2027, wMonth: 1, wDay: 1, wDayOfWeek: 5, wHour: 12,
            wMinute: 0, wSecond: 0, wMilliseconds: 0 };
        assert!(format.render(&t).ends_with("12:00:00 PM"));
    }

    #[test]
    fn numeric_date_and_persistence() {
        let format = Format([2, 2, 2, 0, 2, 0, 1, 0, 1, 1]);
        assert_eq!(format.example(), "2027-01-01 · 00:00 UTC");
        assert!(Format::load(&format.to_json()) == format);
    }
}
