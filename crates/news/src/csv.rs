//! Splits delimited text into rows, remembering the line each row started on.

pub struct Row {
    pub line: u32,
    pub cells: Vec<String>,
}

/// The delimiter is the candidate that splits one of the first lines into the most cells.
pub fn parse(content: &str) -> Vec<Row> {
    let text = content.trim_start_matches('\u{feff}');
    let head = || text.lines().filter(|l| !l.trim().is_empty()).take(10);
    let delimiter = [',', ';', '\t', '|']
        .into_iter()
        .max_by_key(|d| (head().map(|l| l.matches(*d).count()).max().unwrap_or(0), *d == ','))
        .unwrap_or(',');

    let mut rows = Vec::new();
    let (mut cells, mut cell) = (Vec::new(), String::new());
    let (mut line, mut start, mut quoted) = (1u32, 1u32, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\n' => {
                line = line.saturating_add(1);
                if quoted {
                    cell.push(' ');
                    continue;
                }
                cells.push(std::mem::take(&mut cell));
                rows.push(Row { line: start, cells: std::mem::take(&mut cells) });
                start = line;
            }
            '\r' => {}
            c if c == delimiter && !quoted => cells.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !cells.is_empty() {
        cells.push(cell);
        rows.push(Row { line: start, cells });
    }
    for row in &mut rows {
        for cell in &mut row.cells {
            *cell = cell.trim().to_string();
        }
    }
    rows.retain(|r| r.cells.iter().any(|c| !c.is_empty()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_delimiters_and_line_numbers() {
        let rows = parse("\u{feff}a;b\r\n\r\n\"x;\"\"1\"\"\";2\n\"two\nlines\";3\nlast;4");
        let lines: Vec<u32> = rows.iter().map(|r| r.line).collect();
        assert_eq!(lines, [1, 3, 4, 6]);
        assert_eq!(rows[1].cells, ["x;\"1\"", "2"]);
        assert_eq!(rows[2].cells, ["two lines", "3"]);
        assert!(parse("").is_empty() && parse("\n , \n").is_empty());
    }
}
