//! One cell's text as an attribute value, and a stored value as cell text.
//!
//! Exports write each type in one canonical form, which imports read back
//! exactly. Imports also accept what spreadsheets in other regions write:
//! a decimal comma, `DD.MM.YYYY` dates, and yes/no words in English and
//! Polish.

use attricat_domain::value_type::ValueType;
use chrono::{DateTime, NaiveDate, NaiveTime};
use chrono_tz::Tz;
use rust_decimal::Decimal;
use serde_json::{Value, json};

use super::csv_text::{protect_text, unprotect_text};

const TRUE_WORDS: [&str; 5] = ["true", "yes", "1", "tak", "prawda"];
const FALSE_WORDS: [&str; 5] = ["false", "no", "0", "nie", "fałsz"];
/// `DD.MM.YYYY`, as spreadsheets in Poland and much of Europe write dates.
const DOTTED_DATE_FORMAT: &str = "%d.%m.%Y";
const ISO_DATE_FORMAT: &str = "%Y-%m-%d";
/// Opens a lexicon reference in a label, as in `{{Draft}}`.
const LEXICON_OPEN: &str = "{{";
const LEXICON_CLOSE: &str = "}}";

/// A cell that does not hold a value of its column's type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidCell {
    /// The value type the column expects.
    pub expected: ValueType,
}

/// The value a non-empty cell holds, in the form record writes take. Blank
/// cells hold no value and are not passed here. `choices` are a string
/// attribute's enum codes with their labels, so a cell may name either.
pub fn parse_scalar(
    value_type: ValueType,
    choices: &[(String, Vec<String>)],
    cell: &str,
) -> Result<Value, InvalidCell> {
    let invalid = || InvalidCell {
        expected: value_type,
    };
    let text = unprotect_text(cell);
    let trimmed = text.trim();
    Ok(match value_type {
        ValueType::String => Value::String(choice_code(choices, text)),
        ValueType::Number => {
            let decimal = parse_decimal(trimmed).ok_or_else(invalid)?;
            serde_json::from_str(&decimal.normalize().to_string()).map_err(|_| invalid())?
        }
        ValueType::Integer => json!(
            compact_number(trimmed)
                .parse::<i64>()
                .map_err(|_| invalid())?
        ),
        ValueType::Boolean => {
            let word = trimmed.to_lowercase();
            if TRUE_WORDS.contains(&word.as_str()) {
                Value::Bool(true)
            } else if FALSE_WORDS.contains(&word.as_str()) {
                Value::Bool(false)
            } else {
                return Err(invalid());
            }
        }
        ValueType::Date => {
            let date = NaiveDate::parse_from_str(trimmed, ISO_DATE_FORMAT)
                .or_else(|_| NaiveDate::parse_from_str(trimmed, DOTTED_DATE_FORMAT))
                .map_err(|_| invalid())?;
            Value::String(date.format(ISO_DATE_FORMAT).to_string())
        }
        ValueType::Datetime => {
            // An instant needs its offset; a bare wall-clock time is ambiguous.
            let instant = DateTime::parse_from_rfc3339(trimmed)
                .or_else(|_| DateTime::parse_from_rfc3339(&trimmed.replacen(' ', "T", 1)))
                .map_err(|_| invalid())?;
            Value::String(instant.to_rfc3339())
        }
        ValueType::Time => {
            let (time, zone) = trimmed.split_once(' ').ok_or_else(invalid)?;
            let time = NaiveTime::parse_from_str(time, "%H:%M:%S%.f")
                .or_else(|_| NaiveTime::parse_from_str(time, "%H:%M"))
                .map_err(|_| invalid())?;
            let zone = zone.trim();
            zone.parse::<Tz>().map_err(|_| invalid())?;
            json!({ "time": time.to_string(), "time_zone": zone })
        }
        ValueType::Json => serde_json::from_str(trimmed).map_err(|_| invalid())?,
        ValueType::Relationship | ValueType::File | ValueType::OwnedRecords => {
            return Err(invalid());
        }
    })
}

/// A stored scalar as an export writes it. `exact` is a number's stored
/// decimal text.
pub fn format_scalar(value_type: ValueType, value: &Value, exact: Option<&str>) -> String {
    match (value_type, value) {
        (_, Value::Null) => String::new(),
        (ValueType::String, Value::String(text)) => protect_text(text),
        (ValueType::Number, _) => exact
            .and_then(|text| text.parse::<Decimal>().ok())
            .map(|decimal| decimal.normalize().to_string())
            .unwrap_or_else(|| value.to_string()),
        (ValueType::Time, Value::Object(time)) => format!(
            "{} {}",
            time.get("time").and_then(Value::as_str).unwrap_or_default(),
            time.get("time_zone")
                .and_then(Value::as_str)
                .unwrap_or_default()
        ),
        (ValueType::Json, value) => protect_text(&value.to_string()),
        (_, Value::String(text)) => text.clone(),
        (_, value) => value.to_string(),
    }
}

/// Reads `1 234,5`, `1234.5` and `-0,25` alike. A number with both a comma
/// and a point is ambiguous and refused.
fn parse_decimal(text: &str) -> Option<Decimal> {
    let compact = compact_number(text);
    let normalized = match (compact.contains(','), compact.contains('.')) {
        (true, true) => return None,
        (true, false) if compact.matches(',').count() == 1 => compact.replace(',', "."),
        (true, false) => return None,
        _ => compact,
    };
    normalized.parse::<Decimal>().ok()
}

/// A number without the spaces spreadsheets group digits with.
fn compact_number(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, ' ' | '\u{a0}' | '\u{202f}'))
        .collect()
}

/// The enum code a cell names by code or label, ignoring case; the cell as
/// written when it names none, for the attribute's schema to judge.
fn choice_code(choices: &[(String, Vec<String>)], text: &str) -> String {
    if choices.is_empty() || choices.iter().any(|(code, _)| code == text) {
        return text.to_owned();
    }
    let wanted = text.trim().to_lowercase();
    choices
        .iter()
        .find(|(code, labels)| {
            code.to_lowercase() == wanted
                || labels
                    .iter()
                    .any(|label| plain_label(label).to_lowercase() == wanted)
        })
        .map(|(code, _)| code.clone())
        .unwrap_or_else(|| text.to_owned())
}

/// A label without the braces of its lexicon references, as `{{Draft}}`
/// reads `Draft` where no translation is at hand.
pub fn plain_label(label: &str) -> String {
    label
        .replace(LEXICON_OPEN, "")
        .replace(LEXICON_CLOSE, "")
        .trim()
        .to_owned()
}

/// A string attribute's enum codes with their labels: choice-list labels or
/// status option labels.
pub fn choices(value_schema: Option<&Value>) -> Vec<(String, Vec<String>)> {
    let parsed;
    let schema = match value_schema {
        Some(Value::String(text)) => {
            parsed = serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
            &parsed
        }
        Some(schema) => schema,
        None => return Vec::new(),
    };
    let Some(codes) = schema.get("enum").and_then(Value::as_array) else {
        return Vec::new();
    };
    let enum_labels: std::collections::HashMap<_, _> =
        attricat_validation::choices::enum_value_labels(schema)
            .into_iter()
            .collect();
    let status_options = schema
        .get("x-attricat-status")
        .and_then(|status| status.get("options"))
        .and_then(Value::as_array);
    codes
        .iter()
        .filter_map(Value::as_str)
        .map(|code| {
            let mut labels = Vec::new();
            if let Some(&label) = enum_labels.get(code) {
                labels.push(label.to_owned());
            }
            if let Some(label) = status_options
                .into_iter()
                .flatten()
                .find(|option| option.get("code").and_then(Value::as_str) == Some(code))
                .and_then(|option| option.get("label"))
                .and_then(Value::as_str)
            {
                labels.push(label.to_owned());
            }
            (code.to_owned(), labels)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value_type: ValueType, cell: &str) -> Result<Value, InvalidCell> {
        parse_scalar(value_type, &[], cell)
    }

    #[test]
    fn numbers_take_a_decimal_point_or_comma_and_grouping_spaces() {
        for (cell, expected) in [
            ("19.99", json!(19.99)),
            ("19,99", json!(19.99)),
            ("1 234,50", json!(1234.5)),
            ("1\u{a0}234", json!(1234)),
            ("-0,25", json!(-0.25)),
            ("'-5", json!(-5)),
        ] {
            assert_eq!(parse(ValueType::Number, cell), Ok(expected), "{cell}");
        }
        for cell in ["1,234.5", "1,2,3", "abc", ""] {
            assert!(parse(ValueType::Number, cell).is_err(), "{cell}");
        }
        assert_eq!(parse(ValueType::Integer, "1 200"), Ok(json!(1200)));
        assert!(parse(ValueType::Integer, "1.5").is_err());
    }

    #[test]
    fn booleans_dates_and_times_take_common_spellings() {
        assert_eq!(parse(ValueType::Boolean, "TAK"), Ok(json!(true)));
        assert_eq!(parse(ValueType::Boolean, "no"), Ok(json!(false)));
        assert!(parse(ValueType::Boolean, "maybe").is_err());
        assert_eq!(
            parse(ValueType::Date, "2026-03-01"),
            Ok(json!("2026-03-01"))
        );
        assert_eq!(
            parse(ValueType::Date, "01.03.2026"),
            Ok(json!("2026-03-01"))
        );
        assert!(parse(ValueType::Date, "03/01/2026").is_err());
        assert_eq!(
            parse(ValueType::Datetime, "2026-03-01 09:30:00+01:00"),
            Ok(json!("2026-03-01T09:30:00+01:00"))
        );
        assert!(parse(ValueType::Datetime, "2026-03-01 09:30").is_err());
        assert_eq!(
            parse(ValueType::Time, "09:30 Europe/Warsaw"),
            Ok(json!({"time": "09:30:00", "time_zone": "Europe/Warsaw"}))
        );
        assert!(parse(ValueType::Time, "09:30").is_err());
        assert!(parse(ValueType::Time, "09:30 Mars/Base").is_err());
    }

    #[test]
    fn text_keeps_its_spaces_and_loses_only_the_export_marker() {
        assert_eq!(parse(ValueType::String, " Łódź "), Ok(json!(" Łódź ")));
        assert_eq!(parse(ValueType::String, "'=1+1"), Ok(json!("=1+1")));
        assert_eq!(
            parse(ValueType::Json, "{\"a\": [1]}"),
            Ok(json!({"a": [1]}))
        );
    }

    #[test]
    fn choices_are_named_by_code_or_label() {
        let schema = json!({
            "type": "string",
            "enum": ["draft", "released"],
            "x-attricat-status": {"version": 1, "options": [
                {"code": "draft", "label": "{{Draft}}"},
                {"code": "released", "label": "Wydany"},
            ]},
        });
        let choices = choices(Some(&schema));
        let parse = |cell| parse_scalar(ValueType::String, &choices, cell).unwrap();
        assert_eq!(parse("released"), json!("released"));
        assert_eq!(parse("DRAFT"), json!("draft"));
        assert_eq!(parse("draft "), json!("draft"));
        assert_eq!(parse("wydany"), json!("released"));
        assert_eq!(parse("unknown"), json!("unknown"));
        let labels = choices_from_text();
        assert_eq!(labels[0].1, ["Small"]);
    }

    fn choices_from_text() -> Vec<(String, Vec<String>)> {
        choices(Some(&json!(
            r#"{"type":"string","enum":["s"],"x-attricat-enum-labels":{"s":"Small"}}"#
        )))
    }

    #[test]
    fn formatted_values_parse_back_to_the_same_value() {
        for (value_type, value, exact) in [
            (ValueType::String, json!("=risky"), None),
            (ValueType::String, json!("Zażółć gęślą jaźń"), None),
            (ValueType::Number, json!(19.9), Some("19.90")),
            (ValueType::Number, json!(-3), Some("-3")),
            (ValueType::Integer, json!(42), None),
            (ValueType::Boolean, json!(false), None),
            (ValueType::Date, json!("2026-03-01"), None),
            (
                ValueType::Datetime,
                json!("2026-03-01T09:30:00+00:00"),
                None,
            ),
            (
                ValueType::Time,
                json!({"time": "09:30:00", "time_zone": "Europe/Warsaw"}),
                None,
            ),
            (
                ValueType::Time,
                json!({"time": "09:30:00.250", "time_zone": "Europe/Warsaw"}),
                None,
            ),
            (ValueType::Json, json!({"tags": ["a", "-b"]}), None),
            (ValueType::Json, json!(-1), None),
        ] {
            let cell = format_scalar(value_type, &value, exact);
            assert_eq!(parse(value_type, &cell), Ok(value.clone()), "{cell}");
        }
    }
}
