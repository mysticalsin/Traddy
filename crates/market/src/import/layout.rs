//! Works out how a file is written: delimiter, header, which column is what, and the style of its dates.
use super::fields::{decimals, parse_number, parse_time, split};
use traddy_domain::*;

/// Lines looked at to decide.
const HEAD: usize = 400;

#[derive(Debug)]
pub struct Layout {
    pub format: BarFormat,
    pub delim: u8,
    /// Lines before the first data row.
    skip: usize,
    pub names: Vec<String>,
    pub date: usize,
    /// Set when the time of day has its own column.
    pub time: Option<usize>,
    pub ohlc: [usize; 4],
    pub volume: Option<usize>,
    /// Real volume, used where tick volume is empty.
    pub other_volume: Option<usize>,
    pub spread: Option<usize>,
    pub day_first: bool,
    /// Most digits seen after the decimal mark of a price.
    pub decimals: u8,
}

fn numbered(content: &str) -> impl Iterator<Item = (u32, &str)> {
    // `lines` already removes Windows line ends.
    let text = content.strip_prefix('\u{feff}').unwrap_or(content);
    text.lines().enumerate().map(|(i, l)| (i as u32 + 1, l)).filter(|(_, l)| !l.trim().is_empty())
}

fn delimiter(content: &str) -> Option<u8> {
    let head: Vec<&str> = numbered(content).take(20).map(|x| x.1).collect();
    // A tab or semicolon is never part of a number, a comma can be. So the comma is tried last.
    let mut cells = Vec::new();
    (*b"\t;,").into_iter().find(|&d| {
        let wide = head.iter().filter(|l| {
            split(l, d, &mut cells);
            cells.len() >= 5
        });
        wide.count() * 2 > head.len()
    })
}

impl Layout {
    pub fn detect(content: &str) -> ApiResult<Layout> {
        if numbered(content).next().is_none() {
            return Err(ApiError::invalid("The file is empty.").hint("Export the price history again and choose the new file."));
        }
        if numbered(content).take(HEAD).any(|(_, l)| l.contains('\0')) {
            return Err(ApiError::invalid("The file is not plain text.").hint("Export it as CSV in UTF-8. Excel workbooks and history databases cannot be read."));
        }
        let Some(delim) = delimiter(content) else {
            return Err(ApiError::invalid("The file does not look like a table of prices.")
                .hint("Each line needs a time, open, high, low and close, separated by commas, semicolons or tabs."));
        };
        let mut cells = Vec::new();
        let (_, first) = numbered(content).next().unwrap_or((1, ""));
        split(first, delim, &mut cells);
        let looks_like_data = cells.first().is_some_and(|c| c.starts_with(|x: char| x.is_ascii_digit()));
        let mut l = if looks_like_data {
            Self::without_header(&cells, delim)?
        } else {
            Self::from_header(&cells, delim)?
        };
        l.settle(content)?;
        Ok(l)
    }

    /// Non-empty data lines with their line numbers.
    pub fn rows<'a>(&self, content: &'a str) -> impl Iterator<Item = (u32, &'a str)> + use<'a> {
        numbered(content).skip(self.skip)
    }

    pub fn delim_name(&self) -> &'static str {
        match self.delim {
            b'\t' => "tab",
            b';' => "semicolon",
            _ => "comma",
        }
    }

    /// Time, then open, high, low, close and volume, in the order every platform writes them.
    fn without_header(cells: &[&str], delim: u8) -> ApiResult<Layout> {
        let split_time = cells.get(1).is_some_and(|c| c.contains(':'));
        let o = if split_time { 2 } else { 1 };
        if cells.len() < o + 4 {
            return Err(ApiError::invalid(format!("The rows have {} columns. A bar needs a time and four prices.", cells.len()))
                .hint("Export open, high, low and close, or add a header line with the column names."));
        }
        let mt4 = split_time && delim == b',' && cells[0].len() == 10 && cells[0].as_bytes()[4] == b'.';
        let mut names = vec!["date", "time", "open", "high", "low", "close", "volume"];
        if !split_time {
            names.remove(1);
        }
        let mut names: Vec<String> = names.into_iter().map(String::from).collect();
        names.truncate(cells.len());
        names.extend((names.len()..cells.len()).map(|i| format!("column {}", i + 1)));
        Ok(Layout {
            format: if mt4 { BarFormat::Mt4 } else { BarFormat::Generic },
            delim,
            skip: 0,
            names,
            date: 0,
            time: split_time.then_some(1),
            ohlc: [o, o + 1, o + 2, o + 3],
            volume: (cells.len() > o + 4).then_some(o + 4),
            other_volume: None,
            spread: None,
            day_first: false,
            decimals: 0,
        })
    }

    fn from_header(cells: &[&str], delim: u8) -> ApiResult<Layout> {
        let angled = cells.iter().filter(|c| c.trim().starts_with('<')).count() * 2 > cells.len();
        let keys: Vec<String> =
            cells.iter().map(|c| c.chars().filter(|x| x.is_alphanumeric()).flat_map(char::to_lowercase).collect()).collect();
        // Earlier names win, so a file with both "close" and "adj close" uses the close.
        let find = |names: &[&str]| names.iter().find_map(|n| keys.iter().position(|k| k == n));
        let stamp = find(&["datetime", "timestamp", "dateandtime", "timeutc", "gmttime", "localtime", "opentime", "unix"]);
        let (date, clock) = (find(&["date", "day"]), find(&["time", "hour"]));
        let (date, time) = match (stamp, date, clock) {
            (Some(s), ..) => (Some(s), None),
            (None, Some(d), t) => (Some(d), t),
            (None, None, t) => (t, None),
        };
        let prices = [find(&["open", "o"]), find(&["high", "h"]), find(&["low", "l"]), find(&["close", "c", "last"])];
        let missing: Vec<&str> = [("a time", date), ("open", prices[0]), ("high", prices[1]), ("low", prices[2]), ("close", prices[3])]
            .iter()
            .filter(|x| x.1.is_none())
            .map(|x| x.0)
            .collect();
        let (Some(date), [Some(o), Some(h), Some(l), Some(c)]) = (date, prices) else {
            return Err(ApiError::invalid(format!("The header has no column for {}.", missing.join(", ")))
                .hint("Name the columns time, open, high, low and close. Volume and spread are optional."));
        };
        let names: Vec<String> = cells.iter().map(|c| c.trim().chars().take(60).collect()).collect();
        let tradingview = !angled && names[0] == "time" && (names.get(1).map(String::as_str), time) == (Some("open"), None);
        Ok(Layout {
            format: if angled {
                BarFormat::Mt5
            } else if tradingview {
                BarFormat::TradingView
            } else {
                BarFormat::Generic
            },
            delim,
            skip: 1,
            names,
            date,
            time,
            ohlc: [o, h, l, c],
            volume: find(&["tickvol", "tickvolume", "volume", "vol", "v"]),
            other_volume: find(&["vol", "volume", "realvolume"]),
            spread: find(&["spread"]),
            day_first: false,
            decimals: 0,
        })
    }

    /// Reads the first rows for what a header cannot say: decimals and whether 03/04 is April or March.
    fn settle(&mut self, content: &str) -> ApiResult<()> {
        let mut cells = Vec::new();
        let (mut slashed, mut day_first, mut month_first) = (false, false, false);
        for (_, line) in self.rows(content).take(HEAD) {
            split(line, self.delim, &mut cells);
            for &i in &self.ohlc {
                if let Some(c) = cells.get(i).filter(|c| parse_number(c, self.delim).is_some()) {
                    self.decimals = self.decimals.max(decimals(c));
                }
            }
            let mut parts = cells.get(self.date).copied().unwrap_or("").split('/');
            if let (Some(Ok(a)), Some(Ok(b)), Some(_)) =
                (parts.next().map(str::parse::<u32>), parts.next().map(str::parse::<u32>), parts.next())
                && a <= 31
            {
                slashed = true;
                day_first |= a > 12;
                month_first |= b > 12;
            }
        }
        if slashed && day_first == month_first {
            // Both or neither: a wrong guess would silently scramble the calendar.
            return Err(ApiError::invalid("Dates such as 03/04/2024 can mean March or April, and this file does not say which.")
                .hint("Export dates as 2024-04-03, or include a day after the 12th in the first 400 rows."));
        }
        self.day_first = day_first;
        if self.rows(content).next().is_none() {
            return Err(ApiError::invalid("The file has column names but no rows of prices.").hint("Export the price history again and check that the file is not empty."));
        }
        // A second look with the settled style, so a file of dates nobody can read fails with a clear reason.
        let readable = self.rows(content).take(HEAD).any(|(_, line)| {
            split(line, self.delim, &mut cells);
            let time = self.time.and_then(|i| cells.get(i).copied());
            cells.get(self.date).is_some_and(|d| parse_time(d, time, self.day_first).is_some())
        });
        if !readable {
            return Err(ApiError::invalid("No row has a time Traddy can read.")
                .hint("Use dates like 2024-01-02 03:04, 2024.01.02,03:04 or seconds since 1970."));
        }
        Ok(())
    }
}
