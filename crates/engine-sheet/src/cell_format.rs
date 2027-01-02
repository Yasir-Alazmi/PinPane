//! Shows a number or a date the way its Excel format code asks. A code, or a part of one, that is
//! not fully understood gives `None`, and the caller keeps the plain value.

use calamine::{ExcelDateTime, ExcelDateTimeType};
use umya_spreadsheet::helper::number_format::to_formatted_string;

/// The longest code Excel accepts.
const MAX_CODE_CHARS: usize = 255;
/// 9999-12-31 is the last day Excel knows, counted from 1900 and from 1904.
const LAST_SERIAL: (f64, f64) = (2_958_466.0, 2_957_004.0);

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
const DAYS: [&str; 7] =
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Number { min_int: usize, group: bool, min_dec: usize, max_dec: usize },
    /// A letter of `ymdhs`, or `n` for minutes, and how many times it is written.
    Date(char, usize),
    /// `[h]`, `[m]` or `[s]`: the whole time, past 24 hours or 60 minutes.
    Elapsed(char, usize),
    AmPm,
}

#[derive(Debug, Clone)]
struct Section {
    pieces: Vec<Piece>,
    percent: bool,
}

/// A format code, read once for all the cells that use it.
#[derive(Debug, Clone)]
pub(crate) struct CellFormat {
    sections: Vec<Option<Section>>,
}

impl CellFormat {
    pub(crate) fn parse(code: &str) -> Option<Self> {
        if code.chars().count() > MAX_CODE_CHARS {
            return None;
        }
        let parts = split_sections(code)?;
        if parts.len() > 4 {
            return None;
        }
        let sections: Vec<_> = parts.iter().map(|part| parse_section(part)).collect();
        sections.iter().any(Option::is_some).then_some(Self { sections })
    }

    pub(crate) fn show(&self, value: f64, is_1904: bool) -> Option<String> {
        if !value.is_finite() {
            return None;
        }
        let index = match self.sections.len() {
            1 => 0,
            2 => usize::from(value < 0.0),
            _ if value > 0.0 => 0,
            _ if value < 0.0 => 1,
            _ => 2,
        };
        let section = self.sections.get(index)?.as_ref()?;
        let is_date = section
            .pieces
            .iter()
            .any(|p| matches!(p, Piece::Date(..) | Piece::Elapsed(..) | Piece::AmPm));
        let text = if is_date {
            show_date(section, value, is_1904)?
        } else {
            let (text, is_zero) = show_number(section, value.abs())?;
            // Excel shows -0.1 as "0", not "-0", when the code has no part for negatives.
            let sign = if self.sections.len() == 1 && value < 0.0 && !is_zero { "-" } else { "" };
            format!("{sign}{text}")
        };
        Some(text.trim().to_owned())
    }
}

/// Split on `;` outside quotes. A condition such as `[>100]` changes which part applies: `None`.
fn split_sections(code: &str) -> Option<Vec<String>> {
    let mut parts = vec![String::new()];
    let mut chars = code.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if c == ';' && !quoted {
            parts.push(String::new());
            continue;
        }
        if c == '[' && !quoted && matches!(chars.peek(), Some('<' | '>' | '=')) {
            return None;
        }
        let part = parts.last_mut()?;
        part.push(c);
        if c == '"' {
            quoted = !quoted;
        } else if matches!(c, '\\' | '_' | '*') && !quoted {
            part.push(chars.next()?);
        }
    }
    (!quoted).then_some(parts)
}

fn parse_section(text: &str) -> Option<Section> {
    let chars: Vec<char> = text.chars().collect();
    let mut section = Section { pieces: Vec::new(), percent: false };
    let (mut slash, mut foreign) = (false, false);
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let rest = chars.get(i + 1..)?;
        let run = |set: &str| {
            chars[i..].iter().take_while(|x| set.contains(x.to_ascii_lowercase())).count()
        };
        let mut used = 1;
        match c {
            '"' => {
                let end = rest.iter().position(|&x| x == '"')?;
                section.pieces.push(Piece::Text(rest[..end].iter().collect()));
                used = end + 2;
            }
            '\\' => {
                section.pieces.push(Piece::Text(rest.first()?.to_string()));
                used = 2;
            }
            '_' => {
                section.pieces.push(Piece::Text(" ".to_owned()));
                used = 2;
            }
            '*' => used = 2,
            '[' => {
                let end = rest.iter().position(|&x| x == ']')?;
                let inside: String = rest[..end].iter().collect();
                if let Some(piece) = parse_bracket(&inside, &mut foreign)? {
                    section.pieces.push(piece);
                }
                used = end + 2;
            }
            '0' | '#' | '?' => {
                used = run("0#?,.");
                section.pieces.push(parse_digits(&chars[i..i + used])?);
            }
            '.' if matches!(rest.first(), Some('0' | '#' | '?')) => {
                used = run("0#?,.");
                section.pieces.push(parse_digits(&chars[i..i + used])?);
            }
            '%' if !section.percent => {
                section.percent = true;
                section.pieces.push(Piece::Text("%".to_owned()));
            }
            'a' | 'A' => {
                let word: String = chars[i..].iter().take(5).collect();
                if !word.eq_ignore_ascii_case("am/pm") {
                    return None;
                }
                section.pieces.push(Piece::AmPm);
                used = 5;
            }
            'y' | 'm' | 'd' | 'h' | 's' | 'Y' | 'M' | 'D' | 'H' | 'S' => {
                let letter = c.to_ascii_lowercase();
                used = run(&letter.to_string());
                if used > if "hs".contains(letter) { 2 } else { 4 } {
                    return None;
                }
                section.pieces.push(Piece::Date(letter, used));
            }
            '$' | '-' | '+' | '/' | '(' | ')' | ':' | ' ' | ',' | '.' | '\'' => {
                slash |= c == '/';
                section.pieces.push(Piece::Text(c.to_string()));
            }
            _ if !c.is_ascii() => section.pieces.push(Piece::Text(c.to_string())),
            _ => return None,
        }
        i += used;
    }

    let count = |test: fn(&Piece) -> bool| section.pieces.iter().filter(|&p| test(p)).count();
    let numbers = count(|p| matches!(p, Piece::Number { .. }));
    let dates = count(|p| matches!(p, Piece::Date(..) | Piece::Elapsed(..) | Piece::AmPm));
    let names = count(|p| matches!(p, Piece::Date('m' | 'd', 3..)));
    let mixed = numbers > 1 || (numbers == 1 && (dates > 0 || slash));
    if mixed || (section.percent && numbers == 0) || (foreign && names > 0) {
        return None;
    }
    mark_minutes(&mut section.pieces);
    Some(section)
}

/// What is inside `[...]`: a colour (nothing to show), a currency sign, or an elapsed time.
/// `foreign` is set when month and day names are asked for in a language other than English.
fn parse_bracket(inside: &str, foreign: &mut bool) -> Option<Option<Piece>> {
    let lower = inside.to_ascii_lowercase();
    if let Some(currency) = inside.strip_prefix('$') {
        let (sign, language) = currency.split_once('-').unwrap_or((currency, ""));
        // More than four digits also pick other digits or another calendar; F400 and F800 mean
        // whatever this computer is set to.
        let is_code = language.len() <= 4 && language.chars().all(|c| c.is_ascii_hexdigit());
        let is_name = language.len() >= 2
            && language.split('-').all(|p| {
                (2..=4).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphabetic())
            });
        let of_this_computer = lower.ends_with("-f400") || lower.ends_with("-f800");
        if !(is_code || is_name) || of_this_computer {
            return None;
        }
        let language = language.to_ascii_lowercase();
        *foreign |= !(language.is_empty() || language.ends_with("09") || language.starts_with("en"));
        return Some((!sign.is_empty()).then(|| Piece::Text(sign.to_owned())));
    }
    let first = lower.chars().next()?;
    if "hms".contains(first) && lower.len() <= 2 && lower.chars().all(|c| c == first) {
        return Some(Some(Piece::Elapsed(first, lower.len())));
    }
    let is_colour = ["black", "white", "red", "green", "blue", "yellow", "magenta", "cyan"]
        .contains(&lower.as_str())
        || lower.strip_prefix("color").is_some_and(|n| n.trim().parse::<u8>().is_ok());
    is_colour.then_some(None)
}

/// `#,##0.00` and its like. A comma after the last digit divides by 1000: `None`.
fn parse_digits(run: &[char]) -> Option<Piece> {
    let dot = run.iter().position(|&c| c == '.').unwrap_or(run.len());
    let (whole, decimals) = (&run[..dot], run.get(dot + 1..).unwrap_or(&[]));
    let optional = |c: &char| matches!(c, '#' | '?');
    let is_bad = whole.first() == Some(&',')
        || whole.last() == Some(&',')
        || decimals.iter().any(|c| matches!(c, ',' | '.'))
        || whole.iter().skip_while(|&c| *c != '0').any(optional)
        || decimals.iter().skip_while(|&c| *c == '0').any(|&c| c == '0');
    let zeros = |part: &[char]| part.iter().filter(|&&c| c == '0').count();
    (!is_bad).then(|| Piece::Number {
        min_int: zeros(whole),
        group: whole.contains(&','),
        min_dec: zeros(decimals),
        max_dec: decimals.len(),
    })
}

/// `m` means minutes right after hours or right before seconds.
fn mark_minutes(pieces: &mut [Piece]) {
    let parts: Vec<(usize, char)> = pieces
        .iter()
        .enumerate()
        .filter_map(|(at, piece)| match piece {
            Piece::Date(c, _) | Piece::Elapsed(c, _) => Some((at, *c)),
            _ => None,
        })
        .collect();
    for (n, &(at, _)) in parts.iter().enumerate() {
        let after_hours = n > 0 && parts.get(n - 1).is_some_and(|p| p.1 == 'h');
        let before_seconds = parts.get(n + 1).is_some_and(|p| p.1 == 's');
        if let Some(Piece::Date(c @ 'm', 1..=2)) = pieces.get_mut(at)
            && (after_hours || before_seconds)
        {
            *c = 'n';
        }
    }
}

/// The text, and whether the number in it was rounded to zero.
fn show_number(section: &Section, value: f64) -> Option<(String, bool)> {
    let mut out = String::new();
    let mut is_zero = false;
    for piece in &section.pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            &Piece::Number { min_int, group, min_dec, max_dec } => {
                // The library rounds on the decimal digits, as Excel does: 1.005 gives 1.01.
                // It only ever gets a code built here, never the one from the file.
                let percent = if section.percent { "%" } else { "" };
                let code = format!("0.{}{percent}", "0".repeat(max_dec));
                let code = if max_dec == 0 { code.replace('.', "") } else { code };
                let rounded = to_formatted_string(value.to_string(), code);
                let rounded = rounded.trim_end_matches('%');
                is_zero = rounded.chars().all(|c| matches!(c, '0' | '.'));
                let (whole, decimals) = rounded.split_once('.').unwrap_or((rounded, ""));
                let whole = whole.trim_start_matches('0');
                let whole = format!("{}{whole}", "0".repeat(min_int.saturating_sub(whole.len())));
                for (at, digit) in whole.chars().enumerate() {
                    if group && at > 0 && (whole.len() - at) % 3 == 0 {
                        out.push(',');
                    }
                    out.push(digit);
                }
                if max_dec > 0 {
                    let extra = decimals.get(min_dec..)?.trim_end_matches('0');
                    out.push('.');
                    out.push_str(decimals.get(..min_dec)?);
                    out.push_str(extra);
                }
            }
            _ => return None,
        }
    }
    Some((out, is_zero))
}

fn show_date(section: &Section, serial: f64, is_1904: bool) -> Option<String> {
    // Excel rounds to the nearest second first, so 23:59:59.9 is already the next day.
    let whole_seconds = (serial * 86_400.0).round();
    let serial = whole_seconds / 86_400.0;
    let last = if is_1904 { LAST_SERIAL.1 } else { LAST_SERIAL.0 };
    if !(0.0..last).contains(&serial) {
        return None;
    }
    let date = ExcelDateTime::new(serial, ExcelDateTimeType::DateTime, is_1904);
    let (year, month, day, hour, minute, second, _) = date.to_ymd_hms_milli();
    let whole_seconds = whole_seconds as u64;
    let has_half_days = section.pieces.contains(&Piece::AmPm);
    let pad = |n: u64, width: usize| format!("{n:0width$}");
    let mut out = String::new();
    for piece in &section.pieces {
        match piece {
            Piece::Text(text) => out.push_str(text),
            Piece::AmPm => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            &Piece::Elapsed(unit, width) => {
                let size = match unit {
                    'h' => 3600,
                    'm' => 60,
                    _ => 1,
                };
                out.push_str(&pad(whole_seconds / size, width));
            }
            // Excel has no day before 1 January 1900; its "0 January" is best left alone.
            Piece::Date('y' | 'm' | 'd', _) if serial < 1.0 && !is_1904 => return None,
            Piece::Date('y', 1 | 2) => out.push_str(&pad(u64::from(year) % 100, 2)),
            Piece::Date('y', _) => out.push_str(&pad(year.into(), 4)),
            Piece::Date('m', width @ 3..) => {
                let name = MONTHS.get(usize::from(month).checked_sub(1)?)?;
                out.push_str(if *width == 3 { name.get(..3)? } else { name });
            }
            Piece::Date('d', width @ 3..) => {
                let days = serial as usize + if is_1904 { 1462 } else { 0 };
                let name = DAYS.get((days + 6) % 7)?;
                out.push_str(if *width == 3 { name.get(..3)? } else { name });
            }
            &Piece::Date(unit, width) => {
                let n = match unit {
                    'm' => month,
                    'd' => day,
                    'h' if has_half_days => (hour + 11) % 12 + 1,
                    'h' => hour,
                    'n' => minute,
                    _ => second,
                };
                out.push_str(&pad(n.into(), width));
            }
            Piece::Number { .. } => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::CellFormat;

    fn show(value: f64, code: &str) -> Option<String> {
        CellFormat::parse(code)?.show(value, false)
    }

    #[test]
    fn shows_numbers_and_dates_as_excel_does() {
        for (value, code, expected) in [
            (0.12345, "0%", "12%"),
            (0.12345, "0.00%", "12.35%"),
            (-0.5, "0%;(0%)", "(50%)"),
            (1_234_567.891, "#,##0.00", "1,234,567.89"),
            (1.005, "0.00", "1.01"),
            (2.5, "0", "3"),
            (-0.5, "0", "-1"),
            (5.1, "0.##", "5.1"),
            (123.0, "00000", "00123"),
            (-1234.5, "#,##0.00", "-1,234.50"),
            (-1234.5, "#,##0.00_);(#,##0.00)", "(1,234.50)"),
            (-1234.5, "$#,##0.00", "-$1,234.50"),
            (1234.5, "#,##0.00 \"ر.س\"", "1,234.50 ر.س"),
            (1234.5, "[$ر.س-401] #,##0.00", "ر.س 1,234.50"),
            (0.0, "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)", "-"),
            (7.0, "\"عدد \"0\" قطعة\"", "عدد 7 قطعة"),
            (-3.0, "0;[Red]-0", "-3"),
            (0.0, "0;-0;", ""),
            (46_358.0, "dd/mm/yyyy", "02/12/2026"),
            (46_358.0, "d-mmm-yy", "2-Dec-26"),
            (46_358.0, "dddd, d mmmm yyyy;@", "Wednesday, 2 December 2026"),
            (46_358.75, "yyyy-mm-dd hh:mm:ss", "2026-12-02 18:00:00"),
            (46_358.75, "m/d/yy h:mm AM/PM", "12/2/26 6:00 PM"),
            (1.520_833_333_333_333_3, "[h]:mm", "36:30"),
            (0.5, "h\"س\" mm\"د\"", "12س 00د"),
            (0.25, "mm:ss", "00:00"),
            // Read from Excel itself.
            (-0.12345, "0", "0"),
            (-0.12345, "\"$\"#,##0", "$0"),
            (-0.12345, "#", ""),
            (-0.001, "0.00", "0.00"),
            (-0.001, "0.0%", "-0.1%"),
            (-0.001, "#,##0.00;-#,##0.00", "-0.00"),
            (-5.0, "\"abc\"", "-abc"),
            (1.0, "0.##", "1."),
            (46_358.999_999, "dd/mm/yyyy hh:mm", "03/12/2026 00:00"),
            (46_358.999_999, "ddd d mmm", "Thu 3 Dec"),
            (46_358.999_994, "dd/mm/yyyy", "02/12/2026"),
            (60_000.123_456, "h:mm:ss", "2:57:47"),
            (100.041_666_6, "[h]:mm", "2401:00"),
            (100.041_666_6, "h:mm AM/PM", "1:00 AM"),
        ] {
            assert_eq!(show(value, code).as_deref(), Some(expected), "{value} as {code}");
        }
    }

    #[test]
    fn a_day_counted_from_1904_is_the_same_day() {
        let shown = CellFormat::parse("ddd yyyy-mm-dd").and_then(|f| f.show(44_896.0, true));
        assert_eq!(shown.as_deref(), Some("Wed 2026-12-02"));
    }

    #[test]
    fn leaves_the_plain_value_when_the_code_is_not_understood() {
        for code in [
            "General", "@", "0.00E+00", "# ?/?", "[>100]0;0.0", "0,", "000-00-0000", "mm:ss.0",
            "[$-F800]dddd", "[$-2060401]B2dd/mm/yyyy", "[$-401]d mmmm yyyy", "\"open", "0;0;0;@;0",
            "[", "\\", "0%%", "yyyyyyyy", "",
        ] {
            let shown = show(1234.5, code);
            assert!(shown.is_none() || code.is_empty(), "{code}: {shown:?}");
        }
        for part in ["0", "[", "\"", "\\", "_", ";", "[$-", "م", "\u{0}", "#,", "yy", "0.0;"] {
            for length in [250, 1_000_000] {
                let code = part.repeat(length / part.chars().count());
                let start = std::time::Instant::now();
                let shown = show(1.5, &code);
                assert!(start.elapsed().as_millis() < 500, "{part} x {length} is slow");
                assert!(length == 250 || shown.is_none(), "{part} x {length}");
            }
        }
        assert_eq!(show(1e300, "dd/mm/yyyy"), None);
        assert_eq!(show(-1.0, "dd/mm/yyyy"), None);
        assert_eq!(show(f64::NAN, "0.00"), None);
    }
}
