//! Reading and writing CSV text as spreadsheets save it (RFC 4180): UTF-8
//! with or without a byte order mark, a comma, semicolon or tab between
//! fields, fields in double quotes when they hold a separator, a quote or a
//! line break, and `""` for a quote inside one.

use attricat_domain::model::{CsvSeparator, MAX_CSV_IMPORT_COLUMNS, MAX_CSV_IMPORT_ROWS};

const UTF8_BYTE_ORDER_MARK: &str = "\u{feff}";
const QUOTE: char = '"';
/// Marks a cell as text in spreadsheets. Exports put it before text that a
/// spreadsheet would run as a formula; imports take it off again.
const TEXT_MARKER: char = '\'';
/// First characters that make a spreadsheet read a cell as a formula.
const FORMULA_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// Why a file cannot be read as CSV.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CsvProblem {
    /// The file is not UTF-8 text.
    NotUtf8,
    /// The file has no header row.
    Empty,
    /// A quoted field never ends, or text follows its closing quote; `line`
    /// is where the field starts.
    Malformed {
        line: usize,
    },
    /// A row has more fields than the header.
    RowTooLong {
        row: usize,
        columns: usize,
    },
    TooManyRows {
        max: usize,
    },
    TooManyColumns {
        max: usize,
    },
}

impl std::fmt::Display for CsvProblem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotUtf8 => {
                formatter.write_str("the file is not UTF-8 text; save it as CSV UTF-8")
            }
            Self::Empty => formatter.write_str("the file has no header row"),
            Self::Malformed { line } => {
                write!(
                    formatter,
                    "a quoted field starting on line {line} is not closed properly"
                )
            }
            Self::RowTooLong { row, columns } => {
                write!(
                    formatter,
                    "row {row} has more than the header's {columns} columns"
                )
            }
            Self::TooManyRows { max } => write!(formatter, "the file has more than {max} rows"),
            Self::TooManyColumns { max } => {
                write!(formatter, "the file has more than {max} columns")
            }
        }
    }
}

/// One data row and its number as a spreadsheet shows it (the header is 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvRow {
    pub number: usize,
    pub cells: Vec<String>,
}

/// A parsed file: its header and its non-blank data rows, each as wide as
/// the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvTable {
    pub separator: CsvSeparator,
    pub header: Vec<String>,
    pub rows: Vec<CsvRow>,
}

/// Parses a whole file, choosing the separator from its header row.
pub fn parse(bytes: &[u8]) -> Result<CsvTable, CsvProblem> {
    // UTF-16 without a byte order mark reads as UTF-8 full of NUL characters,
    // which the database cannot store.
    let text = std::str::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or(CsvProblem::NotUtf8)?;
    let text = text.strip_prefix(UTF8_BYTE_ORDER_MARK).unwrap_or(text);
    let separator = detect_separator(text);
    parse_with(text, separator)
}

/// A file [`parse`] accepted, as text without its byte order mark.
pub fn content_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix(UTF8_BYTE_ORDER_MARK)
        .unwrap_or(&text)
        .to_owned()
}

/// Parses text whose separator is known.
pub fn parse_with(text: &str, separator: CsvSeparator) -> Result<CsvTable, CsvProblem> {
    let text = text.strip_prefix(UTF8_BYTE_ORDER_MARK).unwrap_or(text);
    let mut records = Records::new(text, separator.char());
    let header = loop {
        match records.next_record()? {
            None => return Err(CsvProblem::Empty),
            Some((_, fields)) if is_blank(&fields) => continue,
            Some((_, fields)) => break fields,
        }
    };
    if header.len() > MAX_CSV_IMPORT_COLUMNS {
        return Err(CsvProblem::TooManyColumns {
            max: MAX_CSV_IMPORT_COLUMNS,
        });
    }
    let header: Vec<String> = header
        .into_iter()
        .map(|cell| cell.trim().to_owned())
        .collect();
    let mut rows = Vec::new();
    while let Some((number, mut cells)) = records.next_record()? {
        if is_blank(&cells) {
            continue;
        }
        if cells.len() > header.len() {
            // Spreadsheets sometimes leave empty fields after the last column.
            if cells[header.len()..]
                .iter()
                .any(|cell| !cell.trim().is_empty())
            {
                return Err(CsvProblem::RowTooLong {
                    row: number,
                    columns: header.len(),
                });
            }
            cells.truncate(header.len());
        }
        cells.resize(header.len(), String::new());
        if rows.len() == MAX_CSV_IMPORT_ROWS {
            return Err(CsvProblem::TooManyRows {
                max: MAX_CSV_IMPORT_ROWS,
            });
        }
        rows.push(CsvRow { number, cells });
    }
    Ok(CsvTable {
        separator,
        header,
        rows,
    })
}

fn is_blank(fields: &[String]) -> bool {
    fields.iter().all(|field| field.trim().is_empty())
}

/// The separator the header row uses most outside quotes; a comma when it
/// holds none.
fn detect_separator(text: &str) -> CsvSeparator {
    let mut counts = [0usize; 3];
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            QUOTE => quoted = !quoted,
            '\n' | '\r' if !quoted => break,
            _ if quoted => {}
            ',' => counts[0] += 1,
            ';' => counts[1] += 1,
            '\t' => counts[2] += 1,
            _ => {}
        }
    }
    let candidates = [
        CsvSeparator::Comma,
        CsvSeparator::Semicolon,
        CsvSeparator::Tab,
    ];
    let (index, count) = counts
        .iter()
        .enumerate()
        .max_by_key(|(index, count)| (**count, std::cmp::Reverse(*index)))
        .expect("three candidates");
    if *count == 0 {
        CsvSeparator::Comma
    } else {
        candidates[index]
    }
}

/// Splits text into records, counting spreadsheet rows: every record is one
/// row, however many line breaks its quoted fields hold.
struct Records<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    separator: char,
    /// The line the next record starts on, from 1.
    line: usize,
    /// The spreadsheet row of the next record, from 1.
    row: usize,
}

impl<'a> Records<'a> {
    fn new(text: &'a str, separator: char) -> Self {
        Self {
            chars: text.chars().peekable(),
            separator,
            line: 1,
            row: 1,
        }
    }

    fn next_record(&mut self) -> Result<Option<(usize, Vec<String>)>, CsvProblem> {
        if self.chars.peek().is_none() {
            return Ok(None);
        }
        let row = self.row;
        self.row += 1;
        let mut fields = Vec::new();
        let mut field = String::new();
        loop {
            // At the start of a field.
            if self.chars.peek() == Some(&QUOTE) {
                let started = self.line;
                self.chars.next();
                loop {
                    match self.chars.next() {
                        None => return Err(CsvProblem::Malformed { line: started }),
                        Some(QUOTE) if self.chars.peek() == Some(&QUOTE) => {
                            self.chars.next();
                            field.push(QUOTE);
                        }
                        Some(QUOTE) => break,
                        Some(ch) => {
                            if ch == '\n' {
                                self.line += 1;
                            }
                            field.push(ch);
                        }
                    }
                }
                match self.chars.peek() {
                    None | Some('\n' | '\r') => {}
                    Some(ch) if *ch == self.separator => {}
                    Some(_) => return Err(CsvProblem::Malformed { line: started }),
                }
            }
            match self.chars.next() {
                None => {
                    fields.push(std::mem::take(&mut field));
                    return Ok(Some((row, fields)));
                }
                Some(ch) if ch == self.separator => {
                    fields.push(std::mem::take(&mut field));
                }
                Some('\r') => {
                    if self.chars.peek() == Some(&'\n') {
                        self.chars.next();
                    }
                    self.line += 1;
                    fields.push(std::mem::take(&mut field));
                    return Ok(Some((row, fields)));
                }
                Some('\n') => {
                    self.line += 1;
                    fields.push(std::mem::take(&mut field));
                    return Ok(Some((row, fields)));
                }
                Some(ch) => {
                    field.push(ch);
                    // The rest of an unquoted field, up to its end.
                    while let Some(&next) = self.chars.peek() {
                        if next == self.separator || next == '\n' || next == '\r' {
                            break;
                        }
                        field.push(next);
                        self.chars.next();
                    }
                }
            }
        }
    }
}

/// Text a spreadsheet keeps as written: a leading formula character gets the
/// text marker, as does a leading marker, so [`unprotect_text`] restores it.
pub fn protect_text(text: &str) -> String {
    match text.chars().next() {
        Some(first) if first == TEXT_MARKER || FORMULA_STARTS.contains(&first) => {
            format!("{TEXT_MARKER}{text}")
        }
        _ => text.to_owned(),
    }
}

/// Takes off the text marker [`protect_text`] adds. A marker before other
/// text is part of the value.
pub fn unprotect_text(text: &str) -> &str {
    match text.strip_prefix(TEXT_MARKER) {
        Some(rest)
            if rest
                .chars()
                .next()
                .is_some_and(|first| first == TEXT_MARKER || FORMULA_STARTS.contains(&first)) =>
        {
            rest
        }
        _ => text,
    }
}

/// Writes rows of fields as CSV lines ending in CRLF, quoting what needs it.
pub struct CsvWriter {
    separator: char,
    output: String,
}

impl CsvWriter {
    /// Starts with a byte order mark, so spreadsheets read the file as UTF-8.
    pub fn new(separator: CsvSeparator) -> Self {
        Self {
            separator: separator.char(),
            output: UTF8_BYTE_ORDER_MARK.to_owned(),
        }
    }

    pub fn write_row<S: AsRef<str>>(&mut self, fields: &[S]) {
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                self.output.push(self.separator);
            }
            let field = field.as_ref();
            let needs_quotes = field.contains([self.separator, QUOTE, '\n', '\r'])
                || field.starts_with(' ')
                || field.ends_with(' ');
            if needs_quotes {
                self.output.push(QUOTE);
                for ch in field.chars() {
                    if ch == QUOTE {
                        self.output.push(QUOTE);
                    }
                    self.output.push(ch);
                }
                self.output.push(QUOTE);
            } else {
                self.output.push_str(field);
            }
        }
        self.output.push_str("\r\n");
    }

    pub fn finish(self) -> String {
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(table: &CsvTable) -> Vec<Vec<&str>> {
        table
            .rows
            .iter()
            .map(|row| row.cells.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn reads_utf8_with_and_without_a_byte_order_mark() {
        let plain = parse("nazwa,miasto\nŻółw,Łódź\n".as_bytes()).unwrap();
        let marked = parse("\u{feff}nazwa,miasto\nŻółw,Łódź\n".as_bytes()).unwrap();
        assert_eq!(plain, marked);
        assert_eq!(plain.header, ["nazwa", "miasto"]);
        assert_eq!(rows(&plain), [["Żółw", "Łódź"]]);
    }

    #[test]
    fn refuses_text_that_is_not_utf8() {
        // "Łódź" in Windows-1250.
        assert_eq!(parse(b"name\n\xa3\xf3d\x9f\n"), Err(CsvProblem::NotUtf8));
        // "a", a line break and "b" in UTF-16 without a byte order mark.
        assert_eq!(parse(b"a\0\n\0b\0"), Err(CsvProblem::NotUtf8));
    }

    #[test]
    fn detects_comma_semicolon_and_tab_separators() {
        for (text, separator) in [
            ("a,b\n1,2", CsvSeparator::Comma),
            ("a;b\n1;2", CsvSeparator::Semicolon),
            ("a\tb\n1\t2", CsvSeparator::Tab),
            // Separators inside quotes do not count.
            ("\"a;b;c\",d\n1,2", CsvSeparator::Comma),
            ("single\nvalue", CsvSeparator::Comma),
        ] {
            let table = parse(text.as_bytes()).unwrap();
            assert_eq!(table.separator, separator, "{text:?}");
        }
        let table = parse("cena;opis\n19,99;\"a; b\"\n".as_bytes()).unwrap();
        assert_eq!(rows(&table), [["19,99", "a; b"]]);
    }

    #[test]
    fn reads_quoted_fields_with_quotes_separators_and_line_breaks() {
        let table =
            parse(b"title,note\r\n\"Say \"\"hi\"\"\",\"one, two\"\r\n\"multi\r\nline\",plain\r\n")
                .unwrap();
        assert_eq!(
            rows(&table),
            [["Say \"hi\"", "one, two"], ["multi\r\nline", "plain"]]
        );
        assert_eq!(table.rows[1].number, 3);
    }

    #[test]
    fn numbers_rows_as_a_spreadsheet_does_and_skips_blank_ones() {
        let table = parse(b"a,b\n1,2\n\n,\n\"x\ny\",3\n4,5").unwrap();
        let numbers: Vec<_> = table.rows.iter().map(|row| row.number).collect();
        assert_eq!(numbers, [2, 5, 6]);
    }

    #[test]
    fn pads_short_rows_and_drops_empty_trailing_fields() {
        let table = parse(b"a,b,c\n1\n1,2,3,,\n").unwrap();
        assert_eq!(rows(&table), [["1", "", ""], ["1", "2", "3"]]);
        assert_eq!(
            parse(b"a,b\n1,2,3\n"),
            Err(CsvProblem::RowTooLong { row: 2, columns: 2 })
        );
    }

    #[test]
    fn reports_where_a_quoted_field_goes_wrong() {
        assert_eq!(
            parse(b"a,b\n1,\"open\n2,3\n"),
            Err(CsvProblem::Malformed { line: 2 })
        );
        assert_eq!(
            parse(b"a,b\n1,2\n\"closed\"text,3\n"),
            Err(CsvProblem::Malformed { line: 3 })
        );
    }

    #[test]
    fn refuses_empty_files_and_files_over_the_limits() {
        assert_eq!(parse(b""), Err(CsvProblem::Empty));
        assert_eq!(parse(b"\n\n"), Err(CsvProblem::Empty));
        let wide = vec!["c"; MAX_CSV_IMPORT_COLUMNS + 1].join(",");
        assert_eq!(
            parse(wide.as_bytes()),
            Err(CsvProblem::TooManyColumns {
                max: MAX_CSV_IMPORT_COLUMNS
            })
        );
        let long = format!("a\n{}", "1\n".repeat(MAX_CSV_IMPORT_ROWS + 1));
        assert_eq!(
            parse(long.as_bytes()),
            Err(CsvProblem::TooManyRows {
                max: MAX_CSV_IMPORT_ROWS
            })
        );
    }

    #[test]
    fn written_rows_read_back_unchanged() {
        for separator in CsvSeparator::ALL {
            let fields = vec![
                vec!["title", "note", "price"],
                vec!["Żółta łódź", "a, b; c\td", "19.99"],
                vec!["say \"hi\"", "line\nbreak", " padded "],
                vec!["", "\r\n", "last"],
            ];
            let mut writer = CsvWriter::new(*separator);
            for row in &fields {
                writer.write_row(row);
            }
            let table = parse(writer.finish().as_bytes()).unwrap();
            assert_eq!(table.separator, *separator);
            assert_eq!(table.header, fields[0]);
            assert_eq!(rows(&table), fields[1..]);
        }
    }

    #[test]
    fn protected_text_reads_back_as_written() {
        for text in [
            "=SUM(A1)", "+48 600", "-5", "@home", "'", "'quoted", "''", "plain", "",
        ] {
            let protected = protect_text(text);
            assert!(!protected.starts_with(FORMULA_STARTS), "{protected:?}");
            assert_eq!(unprotect_text(&protected), text);
        }
        // A marker typed before ordinary text is part of the value.
        assert_eq!(unprotect_text("'quoted"), "'quoted");
    }
}
