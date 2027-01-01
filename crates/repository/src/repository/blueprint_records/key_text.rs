//! A unique key value as text people write, and back. Reading takes what
//! spreadsheets in other regions write too: a decimal comma, `DD.MM.YYYY`
//! dates, and yes/no words in English and Polish.

use attricat_domain::value_type::ValueType;
use chrono::{DateTime, NaiveDate, NaiveTime};
use chrono_tz::Tz;
use rust_decimal::Decimal;
use serde_json::{Value, json};

const TRUE_WORDS: [&str; 5] = ["true", "yes", "1", "tak", "prawda"];
const FALSE_WORDS: [&str; 5] = ["false", "no", "0", "nie", "fałsz"];
/// `DD.MM.YYYY`, as spreadsheets in Poland and much of Europe write dates.
const DOTTED_DATE_FORMAT: &str = "%d.%m.%Y";
const ISO_DATE_FORMAT: &str = "%Y-%m-%d";

/// The value `text` writes, or `None` when it writes none of the type.
pub fn parse_key_text(value_type: ValueType, text: &str) -> Option<Value> {
    let trimmed = text.trim();
    Some(match value_type {
        ValueType::String => Value::String(text.to_owned()),
        ValueType::Number => {
            let decimal = parse_decimal(trimmed)?;
            serde_json::from_str(&decimal.normalize().to_string()).ok()?
        }
        ValueType::Integer => json!(compact_number(trimmed).parse::<i64>().ok()?),
        ValueType::Boolean => {
            let word = trimmed.to_lowercase();
            if TRUE_WORDS.contains(&word.as_str()) {
                Value::Bool(true)
            } else if FALSE_WORDS.contains(&word.as_str()) {
                Value::Bool(false)
            } else {
                return None;
            }
        }
        ValueType::Date => {
            let date = NaiveDate::parse_from_str(trimmed, ISO_DATE_FORMAT)
                .or_else(|_| NaiveDate::parse_from_str(trimmed, DOTTED_DATE_FORMAT))
                .ok()?;
            Value::String(date.format(ISO_DATE_FORMAT).to_string())
        }
        ValueType::Datetime => {
            // An instant needs its offset; a bare wall-clock time is ambiguous.
            let instant = DateTime::parse_from_rfc3339(trimmed)
                .or_else(|_| DateTime::parse_from_rfc3339(&trimmed.replacen(' ', "T", 1)))
                .ok()?;
            Value::String(instant.to_rfc3339())
        }
        ValueType::Time => {
            let (time, zone) = trimmed.split_once(' ')?;
            let time = NaiveTime::parse_from_str(time, "%H:%M:%S%.f")
                .or_else(|_| NaiveTime::parse_from_str(time, "%H:%M"))
                .ok()?;
            let zone = zone.trim();
            zone.parse::<Tz>().ok()?;
            json!({ "time": time.to_string(), "time_zone": zone })
        }
        ValueType::Json => serde_json::from_str(trimmed).ok()?,
        ValueType::Relationship | ValueType::File | ValueType::OwnedRecords => {
            return None;
        }
    })
}

/// A stored value as text. `exact` is a number's stored decimal text.
pub fn format_key_text(value_type: ValueType, value: &Value, exact: Option<&str>) -> String {
    match (value_type, value) {
        (_, Value::Null) => String::new(),
        (ValueType::String, Value::String(text)) => text.clone(),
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
        (ValueType::Json, value) => value.to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_a_decimal_point_or_comma_and_grouping_spaces() {
        for (cell, expected) in [
            ("19.99", json!(19.99)),
            ("19,99", json!(19.99)),
            ("1 234,50", json!(1234.5)),
            ("1\u{a0}234", json!(1234)),
            ("-0,25", json!(-0.25)),
        ] {
            assert_eq!(
                parse_key_text(ValueType::Number, cell),
                Some(expected),
                "{cell}"
            );
        }
        for cell in ["1,234.5", "1,2,3", "abc", ""] {
            assert!(parse_key_text(ValueType::Number, cell).is_none(), "{cell}");
        }
        assert_eq!(
            parse_key_text(ValueType::Integer, "1 200"),
            Some(json!(1200))
        );
        assert!(parse_key_text(ValueType::Integer, "1.5").is_none());
    }

    #[test]
    fn booleans_dates_and_times_take_common_spellings() {
        assert_eq!(parse_key_text(ValueType::Boolean, "TAK"), Some(json!(true)));
        assert_eq!(parse_key_text(ValueType::Boolean, "no"), Some(json!(false)));
        assert!(parse_key_text(ValueType::Boolean, "maybe").is_none());
        assert_eq!(
            parse_key_text(ValueType::Date, "2026-03-01"),
            Some(json!("2026-03-01"))
        );
        assert_eq!(
            parse_key_text(ValueType::Date, "01.03.2026"),
            Some(json!("2026-03-01"))
        );
        assert!(parse_key_text(ValueType::Date, "03/01/2026").is_none());
        assert_eq!(
            parse_key_text(ValueType::Datetime, "2026-03-01 09:30:00+01:00"),
            Some(json!("2026-03-01T09:30:00+01:00"))
        );
        assert!(parse_key_text(ValueType::Datetime, "2026-03-01 09:30").is_none());
        assert_eq!(
            parse_key_text(ValueType::Time, "09:30 Europe/Warsaw"),
            Some(json!({"time": "09:30:00", "time_zone": "Europe/Warsaw"}))
        );
        assert!(parse_key_text(ValueType::Time, "09:30").is_none());
        assert!(parse_key_text(ValueType::Time, "09:30 Mars/Base").is_none());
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
            let cell = format_key_text(value_type, &value, exact);
            assert_eq!(
                parse_key_text(value_type, &cell),
                Some(value.clone()),
                "{cell}"
            );
        }
    }
}
