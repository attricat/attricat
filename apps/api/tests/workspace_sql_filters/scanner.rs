//! Finds SQL statements in the Rust sources that read or write a workspace
//! table without constraining `workspace_id`.
//!
//! This is a lexical check, not a SQL parser. It reads every string literal
//! outside test code (`#[cfg(test)]` modules, `tests.rs`, and `tests/` or
//! `benches/` directories), expands `{NAME}` placeholders that name a
//! `const` or `let` string literal of the same file, treats one that starts with a statement
//! keyword (`SELECT`, `INSERT`, `UPDATE`, `DELETE`, `WITH`, ...) as one
//! statement, finds the tables it names after `FROM`, `JOIN`, `INTO`,
//! `UPDATE`, `USING` or `TRUNCATE`, and accepts the statement when
//! `workspace_id` appears in a constraining clause: `WHERE`, `ON`, `USING`,
//! `HAVING`, an `INSERT` column list or an `ON CONFLICT` target. A mention
//! only in a select list, `SET`, `ORDER BY` or `RETURNING` does not count.
//!
//! A statement that must not filter by workspace carries a
//! [`EXEMPTION_MARKER`] comment with the reason directly above its SQL text.

use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    path::{Path, PathBuf},
};

/// The comment that exempts the statement below it, followed by the reason.
pub const EXEMPTION_MARKER: &str = "no-workspace-filter:";

/// Code lines without a string literal that may sit between an exemption
/// comment and the SQL text, such as `let rows = sqlx::query_as(`.
const MAX_LINES_BETWEEN_MARKER_AND_SQL: usize = 3;

/// The shortest reason an exemption may give.
const MIN_REASON_LENGTH: usize = 12;

/// The keywords a SQL statement literal starts with.
const STATEMENT_KEYWORDS: &[&str] = &["SELECT", "INSERT", "UPDATE", "DELETE", "WITH", "MERGE"];

/// Keywords after which a table name follows.
const TABLE_KEYWORDS: &[&str] = &["FROM", "JOIN", "INTO", "UPDATE", "USING", "TRUNCATE"];

/// Directories of test, benchmark and build code, which are not scanned.
const TEST_DIRECTORIES: &[&str] = &["tests", "benches", "target"];

/// An out-of-line `#[cfg(test)] mod tests;`, which is not scanned.
const TEST_MODULE_FILE: &str = "tests.rs";

/// The workspace column every tenant table carries.
const WORKSPACE_COLUMN: &str = "workspace_id";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The statement reads or writes these workspace tables without
    /// constraining `workspace_id`.
    Unfiltered { tables: Vec<String> },
    /// The statement carries an exemption comment it does not need.
    NeedlessExemption,
    /// An exemption comment that no SQL statement follows.
    StrayExemption,
    /// An exemption comment without a usable reason.
    MissingReason,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub path: PathBuf,
    pub line: usize,
    pub sql: String,
    pub problem: Problem,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let location = format!("{}:{}", self.path.display(), self.line);
        let excerpt = excerpt(&self.sql);
        match &self.problem {
            Problem::Unfiltered { tables } => write!(
                f,
                "{location}: `{excerpt}` uses {} without constraining workspace_id",
                tables
                    .iter()
                    .map(|table| format!("`{table}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Problem::NeedlessExemption => write!(
                f,
                "{location}: `{excerpt}` already constrains workspace_id; remove its \
                 `{EXEMPTION_MARKER}` comment",
            ),
            Problem::StrayExemption => write!(
                f,
                "{location}: no SQL statement follows this `{EXEMPTION_MARKER}` comment; move it \
                 directly above the SQL text or remove it",
            ),
            Problem::MissingReason => write!(
                f,
                "{location}: `{EXEMPTION_MARKER}` needs a reason of at least {MIN_REASON_LENGTH} \
                 characters saying why the statement cannot reach another workspace's rows",
            ),
        }
    }
}

/// What a developer does about the findings.
pub const HOW_TO_FIX: &str = "\
Every SQL statement on a table with a workspace_id column must constrain \
workspace_id (for example `AND r.workspace_id = $1`, or the column in an \
INSERT list), because workspaces are the tenant boundary and nothing else \
in the database enforces it.

Add the filter even when an earlier statement already checked the \
workspace. Only if the statement must not carry it, for example because it \
is deliberate cross-workspace background work or a secret token selects the \
row, put a comment directly above its SQL text:

    // no-workspace-filter: <why this statement cannot reach another workspace's rows>

See docs/database.md#workspace-filters.";

/// What a scan found.
#[derive(Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// SQL statements read.
    pub statements: usize,
    /// Statements that use a workspace table.
    pub workspace_statements: usize,
    /// Statements that use a workspace table under an exemption comment.
    pub exempt_statements: usize,
}

/// Scans every `.rs` file under `roots` and returns what needs attention.
pub fn scan(repository_root: &Path, roots: &[&str], tables: &BTreeSet<String>) -> Report {
    let mut files = Vec::new();
    for root in roots {
        collect_rust_files(&repository_root.join(root), &mut files);
    }
    files.sort();
    let mut report = Report::default();
    for file in files {
        let source = std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
        let relative = file
            .strip_prefix(repository_root)
            .unwrap_or(&file)
            .to_path_buf();
        scan_source(&relative, &source, tables, &mut report);
    }
    report
}

fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("directory entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if path.is_dir() {
            if !TEST_DIRECTORIES.contains(&name) {
                collect_rust_files(&path, files);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && name != TEST_MODULE_FILE
        {
            files.push(path);
        }
    }
}

/// Checks one file's source.
pub fn scan_source(path: &Path, source: &str, tables: &BTreeSet<String>, report: &mut Report) {
    let lexed = lex(source);
    let bindings: HashMap<&str, &str> = lexed
        .literals
        .iter()
        .filter_map(|literal| Some((literal.binding.as_deref()?, literal.text.as_str())))
        .collect();
    let interpolated = interpolated_names(&lexed.literals);
    let findings = &mut report.findings;
    let mut used_markers = BTreeSet::new();
    for literal in &lexed.literals {
        // A fragment that the file only interpolates is checked where it is
        // used, together with the rest of the statement.
        if let Some(name) = &literal.binding
            && interpolated.contains(name)
            && lexed.identifier_uses.get(name).copied().unwrap_or(0) <= 1
        {
            continue;
        }
        let text = expand_placeholders(&literal.text, &bindings, 0);
        if !is_statement(&text) {
            continue;
        }
        report.statements += 1;
        let marker = exemption_for(&lexed, literal.line);
        if let Some(marker) = marker {
            used_markers.insert(marker.line);
        }
        let sql = strip_sql_comments_and_strings(&text);
        let words = sql_tokens(&sql);
        let used: Vec<String> = referenced_tables(&words)
            .into_iter()
            .filter(|table| tables.contains(table))
            .collect();
        let finding = |problem| Finding {
            path: path.to_path_buf(),
            line: literal.line,
            sql: text.clone(),
            problem,
        };
        if used.is_empty() {
            if marker.is_some() {
                findings.push(finding(Problem::NeedlessExemption));
            }
            continue;
        }
        report.workspace_statements += 1;
        let constrained = constrains_workspace(&words);
        match (constrained, marker) {
            (true, Some(_)) => findings.push(finding(Problem::NeedlessExemption)),
            (true, None) => {}
            (false, Some(marker)) if marker.reason.len() < MIN_REASON_LENGTH => {
                findings.push(Finding {
                    line: marker.line,
                    ..finding(Problem::MissingReason)
                });
            }
            (false, Some(_)) => report.exempt_statements += 1,
            (false, None) => findings.push(finding(Problem::Unfiltered { tables: used })),
        }
    }
    for marker in &lexed.markers {
        if !used_markers.contains(&marker.line) {
            findings.push(Finding {
                path: path.to_path_buf(),
                line: marker.line,
                sql: String::new(),
                problem: Problem::StrayExemption,
            });
        }
    }
}

fn excerpt(sql: &str) -> String {
    const MAX_EXCERPT: usize = 100;
    let collapsed = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_EXCERPT {
        collapsed
    } else {
        let mut cut: String = collapsed.chars().take(MAX_EXCERPT).collect();
        cut.push_str(" …");
        cut
    }
}

fn is_statement(text: &str) -> bool {
    let sql = strip_sql_comments_and_strings(text);
    let mut words = sql.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    let Some(first) = words.find(|word| !word.is_empty()) else {
        return false;
    };
    // Statement literals spell keywords in capitals; prose that happens to
    // start with "With" or "Update" does not.
    if !STATEMENT_KEYWORDS.contains(&first) {
        return false;
    }
    let first_char = sql.trim_start().chars().next();
    first_char.is_some_and(|c| c.is_ascii_uppercase())
        && words.any(|word| matches!(word, "FROM" | "INTO" | "SET" | "SELECT" | "AS"))
}

// ---------------------------------------------------------------------------
// Rust lexing
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Literal {
    /// The line the literal's text starts on, 1-based.
    line: usize,
    text: String,
    /// The name of the `const NAME: &str` or `let name` this literal
    /// initializes, if any.
    binding: Option<String>,
}

#[derive(Debug, Clone)]
struct Marker {
    line: usize,
    reason: String,
}

#[derive(Debug, Default)]
struct Lexed {
    literals: Vec<Literal>,
    markers: Vec<Marker>,
    /// Lines that hold only a `//` comment.
    comment_lines: BTreeSet<usize>,
    /// Lines on which a string literal starts.
    literal_lines: BTreeSet<usize>,
    /// How often each identifier appears in code, outside literals.
    identifier_uses: HashMap<String, usize>,
}

/// Finds the exemption comment above the SQL text that starts on `line`.
fn exemption_for(lexed: &Lexed, line: usize) -> Option<&Marker> {
    let mut code_lines = 0;
    let mut current = line;
    while current > 1 {
        current -= 1;
        if let Some(marker) = lexed.markers.iter().find(|marker| marker.line == current) {
            return Some(marker);
        }
        if lexed.comment_lines.contains(&current) {
            continue;
        }
        if lexed.literal_lines.contains(&current) {
            return None;
        }
        code_lines += 1;
        if code_lines > MAX_LINES_BETWEEN_MARKER_AND_SQL {
            return None;
        }
    }
    None
}

fn lex(source: &str) -> Lexed {
    let chars: Vec<char> = source.chars().collect();
    let mut lexed = Lexed::default();
    let mut index = 0;
    let mut line = 1;
    // Whether the current line had code before a comment started.
    let mut line_has_code = false;
    // `#[cfg(test)]` seen, waiting for the item it applies to.
    let mut pending_test_attribute = false;
    // Brace depth at which a skipped `#[cfg(test)] mod` ends.
    let mut skip_until_depth: Option<usize> = None;
    let mut depth = 0usize;
    // The last few code tokens, to see what a literal initializes.
    let mut recent: Vec<String> = Vec::new();

    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');

    while index < chars.len() {
        let c = chars[index];
        if c == '\n' {
            line += 1;
            line_has_code = false;
            index += 1;
            continue;
        }
        if c.is_whitespace() {
            index += 1;
            continue;
        }
        // Line comment.
        if c == '/' && at(index + 1) == '/' {
            let start = index + 2;
            let mut end = start;
            while end < chars.len() && chars[end] != '\n' {
                end += 1;
            }
            if !line_has_code {
                lexed.comment_lines.insert(line);
                let text: String = chars[start..end].iter().collect();
                let text = text.trim_start_matches(['/', '!']).trim();
                if let Some(reason) = text.strip_prefix(EXEMPTION_MARKER)
                    && skip_until_depth.is_none()
                {
                    lexed.markers.push(Marker {
                        line,
                        reason: reason.trim().to_owned(),
                    });
                }
            }
            index = end;
            continue;
        }
        // Block comment, possibly nested.
        if c == '/' && at(index + 1) == '*' {
            let mut nesting = 1;
            index += 2;
            while index < chars.len() && nesting > 0 {
                if chars[index] == '/' && at(index + 1) == '*' {
                    nesting += 1;
                    index += 2;
                } else if chars[index] == '*' && at(index + 1) == '/' {
                    nesting -= 1;
                    index += 2;
                } else {
                    if chars[index] == '\n' {
                        line += 1;
                    }
                    index += 1;
                }
            }
            continue;
        }
        line_has_code = true;

        // Raw strings: r"..", r#".."#, br#".."#.
        let raw_start = if c == 'r' && matches!(at(index + 1), '"' | '#') {
            Some(index + 1)
        } else if c == 'b' && at(index + 1) == 'r' && matches!(at(index + 2), '"' | '#') {
            Some(index + 2)
        } else {
            None
        };
        if let Some(mut cursor) = raw_start
            && !is_identifier_char(if index == 0 { ' ' } else { chars[index - 1] })
        {
            let mut hashes = 0;
            while at(cursor) == '#' {
                hashes += 1;
                cursor += 1;
            }
            if at(cursor) == '"' {
                cursor += 1;
                let start_line = line;
                let mut text = String::new();
                loop {
                    if cursor >= chars.len() {
                        break;
                    }
                    if chars[cursor] == '"' && (0..hashes).all(|h| at(cursor + 1 + h) == '#') {
                        cursor += 1 + hashes;
                        break;
                    }
                    if chars[cursor] == '\n' {
                        line += 1;
                    }
                    text.push(chars[cursor]);
                    cursor += 1;
                }
                let binding = binding_of(&recent);
                record_literal(
                    &mut lexed,
                    start_line,
                    text,
                    binding,
                    skip_until_depth.is_some(),
                );
                recent.clear();
                index = cursor;
                continue;
            }
        }

        // Ordinary and byte strings.
        if c == '"'
            || (c == 'b' && at(index + 1) == '"' && !is_identifier_char_before(&chars, index))
        {
            let mut cursor = if c == 'b' { index + 2 } else { index + 1 };
            let start_line = line;
            let mut text = String::new();
            while cursor < chars.len() && chars[cursor] != '"' {
                if chars[cursor] == '\\' {
                    let next = at(cursor + 1);
                    if next == '\n' {
                        // Line continuation: skip the newline and indentation.
                        line += 1;
                        cursor += 2;
                        while cursor < chars.len() && chars[cursor].is_whitespace() {
                            if chars[cursor] == '\n' {
                                line += 1;
                            }
                            cursor += 1;
                        }
                        text.push(' ');
                        continue;
                    }
                    text.push(match next {
                        'n' | 't' | 'r' => ' ',
                        other => other,
                    });
                    cursor += 2;
                    continue;
                }
                if chars[cursor] == '\n' {
                    line += 1;
                }
                text.push(chars[cursor]);
                cursor += 1;
            }
            let binding = binding_of(&recent);
            record_literal(
                &mut lexed,
                start_line,
                text,
                binding,
                skip_until_depth.is_some(),
            );
            recent.clear();
            index = cursor + 1;
            continue;
        }

        // Character literals and lifetimes.
        if c == '\'' {
            if at(index + 1) == '\\' {
                let mut cursor = index + 2;
                while cursor < chars.len() && chars[cursor] != '\'' {
                    cursor += 1;
                }
                index = cursor + 1;
            } else if at(index + 2) == '\'' {
                index += 3;
            } else {
                index += 1;
            }
            continue;
        }

        if c == '#'
            && chars[index..]
                .starts_with(&['#', '[', 'c', 'f', 'g', '(', 't', 'e', 's', 't', ')', ']'])
        {
            pending_test_attribute = true;
            index += 12;
            continue;
        }
        if pending_test_attribute && is_identifier_start(c) {
            let mut end = index;
            while end < chars.len() && is_identifier_char(chars[end]) {
                end += 1;
            }
            let word: String = chars[index..end].iter().collect();
            *lexed.identifier_uses.entry(word.clone()).or_default() += 1;
            push_recent(&mut recent, word.clone());
            if word == "mod" {
                // Find the module's opening brace; a `mod name;` ends here.
                let mut cursor = end;
                while cursor < chars.len() && !matches!(chars[cursor], '{' | ';') {
                    cursor += 1;
                }
                if at(cursor) == '{' && skip_until_depth.is_none() {
                    skip_until_depth = Some(depth);
                }
                pending_test_attribute = false;
            } else if !matches!(word.as_str(), "pub" | "crate" | "super" | "in") {
                pending_test_attribute = false;
            }
            index = end;
            continue;
        }
        if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth = depth.saturating_sub(1);
            if skip_until_depth == Some(depth) {
                skip_until_depth = None;
            }
        }
        if is_identifier_start(c) {
            let start = index;
            while index < chars.len() && is_identifier_char(chars[index]) {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            *lexed.identifier_uses.entry(word.clone()).or_default() += 1;
            push_recent(&mut recent, word);
            continue;
        }
        push_recent(&mut recent, c.to_string());
        index += 1;
    }
    lexed
}

fn push_recent(recent: &mut Vec<String>, token: String) {
    const KEPT: usize = 8;
    recent.push(token);
    if recent.len() > KEPT {
        recent.remove(0);
    }
}

/// The name a literal initializes when the tokens before it are
/// `const NAME: &str =`, `const NAME: &'static str =` or `let [mut] name =`.
fn binding_of(recent: &[String]) -> Option<String> {
    let tokens: Vec<&str> = recent.iter().map(String::as_str).collect();
    match tokens.as_slice() {
        [.., "const", name, ":", "&", "str", "="]
        | [.., "const", name, ":", "&", "static", "str", "="]
        | [.., "let", name, "="]
        | [.., "let", "mut", name, "="] => Some((*name).to_owned()),
        _ => None,
    }
}

fn record_literal(
    lexed: &mut Lexed,
    line: usize,
    text: String,
    binding: Option<String>,
    in_test_module: bool,
) {
    lexed.literal_lines.insert(line);
    if !in_test_module {
        lexed.literals.push(Literal {
            line,
            text,
            binding,
        });
    }
}

/// Replaces `{NAME}` placeholders with the same file's `const` or `let`
/// literal of that name, so a shared filter fragment counts where it is used.
fn expand_placeholders(text: &str, bindings: &HashMap<&str, &str>, depth: usize) -> String {
    const MAX_DEPTH: usize = 4;
    if depth >= MAX_DEPTH || !text.contains('{') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_end = after
            .find(|c: char| !is_identifier_char(c))
            .unwrap_or(after.len());
        let name = &after[..name_end];
        if after[name_end..].starts_with('}')
            && let Some(value) = bindings.get(name)
        {
            out.push_str(&expand_placeholders(value, bindings, depth + 1));
            rest = &after[name_end + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Placeholder names that some literal in the file interpolates.
fn interpolated_names(literals: &[Literal]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for literal in literals {
        let mut rest = literal.text.as_str();
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let name_end = after
                .find(|c: char| !is_identifier_char(c))
                .unwrap_or(after.len());
            if name_end > 0 && after[name_end..].starts_with('}') {
                names.insert(after[..name_end].to_owned());
            }
            rest = after;
        }
    }
    names
}

fn is_identifier_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_identifier_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_identifier_char_before(chars: &[char], index: usize) -> bool {
    index > 0 && is_identifier_char(chars[index - 1])
}

// ---------------------------------------------------------------------------
// SQL inspection
// ---------------------------------------------------------------------------

/// Blanks out `-- comments`, `/* comments */`, `'string'` and
/// `$tag$dollar$tag$` literals so that words inside them are not read as SQL.
fn strip_sql_comments_and_strings(sql: &str) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut index = 0;
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    while index < chars.len() {
        let c = chars[index];
        if c == '-' && at(index + 1) == '-' {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            out.push(' ');
            continue;
        }
        if c == '/' && at(index + 1) == '*' {
            index += 2;
            while index < chars.len() && !(chars[index] == '*' && at(index + 1) == '/') {
                index += 1;
            }
            index += 2;
            out.push(' ');
            continue;
        }
        if c == '\'' {
            index += 1;
            while index < chars.len() {
                if chars[index] == '\'' {
                    if at(index + 1) == '\'' {
                        index += 2;
                        continue;
                    }
                    break;
                }
                index += 1;
            }
            index += 1;
            out.push_str("''");
            continue;
        }
        out.push(c);
        index += 1;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Symbol(char),
}

impl Token {
    fn is_word(&self, expected: &str) -> bool {
        matches!(self, Token::Word(word) if word.eq_ignore_ascii_case(expected))
    }
}

/// Splits SQL into words (identifiers, keywords, `$1`, numbers; a qualified
/// `r.workspace_id` stays one word) and single-character symbols.
fn sql_tokens(sql: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, tokens: &mut Vec<Token>| {
        if !word.is_empty() {
            tokens.push(Token::Word(std::mem::take(word)));
        }
    };
    for c in sql.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '"') {
            if c != '"' {
                word.push(c);
            }
        } else {
            flush(&mut word, &mut tokens);
            if !c.is_whitespace() {
                tokens.push(Token::Symbol(c));
            }
        }
    }
    flush(&mut word, &mut tokens);
    tokens
}

/// The unqualified table names a statement reads or writes.
fn referenced_tables(tokens: &[Token]) -> BTreeSet<String> {
    let mut tables = BTreeSet::new();
    let mut index = 0;
    while index < tokens.len() {
        let after_keyword = TABLE_KEYWORDS
            .iter()
            .any(|keyword| tokens[index].is_word(keyword))
            && !(index > 0
                && tokens[index].is_word("FROM")
                && tokens[index - 1].is_word("DISTINCT"));
        index += 1;
        if !after_keyword {
            continue;
        }
        // `FROM ONLY t`, `UPDATE ONLY t`, `JOIN LATERAL (...)`.
        while tokens.get(index).is_some_and(|token| {
            token.is_word("ONLY") || token.is_word("LATERAL") || token.is_word("TABLE")
        }) {
            index += 1;
        }
        while let Some(Token::Word(name)) = tokens.get(index) {
            let name = name.to_ascii_lowercase();
            let name = name.strip_prefix("public.").unwrap_or(&name).to_owned();
            tables.insert(name);
            index += 1;
            // Skip `AS alias` or `alias`, then continue a `FROM a, b` list.
            if tokens.get(index).is_some_and(|token| token.is_word("AS")) {
                index += 1;
            }
            if let Some(Token::Word(alias)) = tokens.get(index)
                && !is_clause_keyword(alias)
            {
                index += 1;
            }
            if tokens.get(index) != Some(&Token::Symbol(',')) {
                break;
            }
            index += 1;
        }
    }
    tables
}

fn is_clause_keyword(word: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "WHERE",
        "JOIN",
        "INNER",
        "LEFT",
        "RIGHT",
        "FULL",
        "CROSS",
        "ON",
        "USING",
        "SET",
        "GROUP",
        "ORDER",
        "LIMIT",
        "OFFSET",
        "RETURNING",
        "VALUES",
        "SELECT",
        "UNION",
        "EXCEPT",
        "INTERSECT",
        "FOR",
        "HAVING",
        "WINDOW",
        "DEFAULT",
        "OVERRIDING",
        "NATURAL",
        "TABLESAMPLE",
        "ON",
        "DO",
    ];
    KEYWORDS
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

/// The clause a token sits in, as far as constraining the workspace goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clause {
    Other,
    /// `WHERE`, `ON`, `USING`, `HAVING`: a mention filters rows.
    Filter,
    /// The column list of `INSERT INTO t (...)`: a mention sets the
    /// workspace of the new row.
    InsertColumns,
    /// `ON CONFLICT (...)`: a mention keeps the upsert in the workspace.
    ConflictTarget,
}

fn is_workspace_column(token: Option<&Token>) -> bool {
    matches!(token, Some(Token::Word(word))
        if word.rsplit('.').next().is_some_and(|column| column.eq_ignore_ascii_case(WORKSPACE_COLUMN)))
}

/// Whether `token` names another row's column, such as `w.id` or
/// `d.workspace_id`, rather than a parameter or a value.
fn is_column_of_another_row(token: Option<&Token>) -> bool {
    match token {
        Some(Token::Word(word)) => {
            is_workspace_column(token)
                || (word.contains('.')
                    && !word.starts_with('$')
                    && !word.starts_with(|c: char| c.is_ascii_digit()))
        }
        _ => false,
    }
}

/// Whether the `workspace_id` at `index` only equates it with another row's
/// column, as in `a.workspace_id = b.workspace_id` or `w.id = t.workspace_id`,
/// which keeps a join inside one workspace but does not say which.
fn is_workspace_join(tokens: &[Token], index: usize) -> bool {
    let equals = Some(&Token::Symbol('='));
    (tokens.get(index + 1) == equals && is_column_of_another_row(tokens.get(index + 2)))
        || (index >= 2
            && tokens.get(index - 1) == equals
            && is_column_of_another_row(tokens.get(index - 2)))
}

/// Whether some `workspace_id` mention constrains rows.
fn constrains_workspace(tokens: &[Token]) -> bool {
    // The clause at each parenthesis depth.
    let mut stack = vec![Clause::Other];
    // Set after `INTO t` / `CONFLICT` so the next `(` opens a column list.
    let mut next_paren: Option<Clause> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        match token {
            Token::Symbol('(') => {
                let inherited = *stack.last().expect("clause stack");
                stack.push(next_paren.take().unwrap_or(inherited));
            }
            Token::Symbol(')') => {
                if stack.len() > 1 {
                    stack.pop();
                }
                next_paren = None;
            }
            Token::Symbol(_) => {}
            Token::Word(word) => {
                let upper = word.to_ascii_uppercase();
                let current = stack.last_mut().expect("clause stack");
                match upper.as_str() {
                    "WHERE" | "ON" | "HAVING" => {
                        // `ON CONFLICT` is not a join condition.
                        if upper == "ON"
                            && tokens.get(index + 1).is_some_and(|t| t.is_word("CONFLICT"))
                        {
                            *current = Clause::Other;
                        } else {
                            *current = Clause::Filter;
                        }
                    }
                    // `JOIN ... USING (workspace_id)` only matches rows of
                    // the same workspace, and `DELETE ... USING` lists tables.
                    "USING" => *current = Clause::Other,
                    // `IS [NOT] DISTINCT FROM` compares; it starts no clause.
                    "FROM" if index > 0 && tokens[index - 1].is_word("DISTINCT") => {}
                    "CONFLICT" => {
                        *current = Clause::Other;
                        next_paren = Some(Clause::ConflictTarget);
                    }
                    "INTO" => {
                        *current = Clause::Other;
                        // `INTO table [AS alias] (` opens the column list.
                        let mut after = index + 2;
                        if tokens.get(after).is_some_and(|token| token.is_word("AS")) {
                            after += 2;
                        }
                        if matches!(tokens.get(index + 1), Some(Token::Word(_)))
                            && tokens.get(after) == Some(&Token::Symbol('('))
                        {
                            next_paren = Some(Clause::InsertColumns);
                        }
                    }
                    "SELECT" | "FROM" | "JOIN" | "SET" | "RETURNING" | "VALUES" | "GROUP"
                    | "ORDER" | "LIMIT" | "OFFSET" | "UPDATE" | "DELETE" | "INSERT" | "WITH"
                    | "UNION" | "EXCEPT" | "INTERSECT" | "WINDOW" | "PARTITION" | "DO" => {
                        *current = Clause::Other;
                        next_paren = None;
                    }
                    _ => {
                        let column = upper.rsplit('.').next().unwrap_or("");
                        let constraining = match current {
                            Clause::Filter => !is_workspace_join(tokens, index),
                            Clause::InsertColumns | Clause::ConflictTarget => true,
                            Clause::Other => false,
                        };
                        if column.eq_ignore_ascii_case(WORKSPACE_COLUMN) && constraining {
                            return true;
                        }
                    }
                }
            }
        }
        index += 1;
    }
    false
}
