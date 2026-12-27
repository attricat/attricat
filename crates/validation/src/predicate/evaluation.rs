//! Evaluating a predicate and describing its failures.

use super::*;
use serde_json::Number;

/// Related data a predicate needs beyond the record's own resolved values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requirements {
    /// Relationship attributes whose targets must be loaded.
    pub linked: BTreeSet<String>,
    /// `(blueprint_code, relationship_code)` pairs of referencing records.
    pub referenced_by: BTreeSet<(String, String)>,
    pub unique: BTreeSet<Vec<String>>,
    pub acyclic: BTreeSet<String>,
    /// Attributes whose last change time is needed.
    pub change_times: BTreeSet<String>,
}

impl Requirements {
    pub fn for_predicates<'a>(predicates: impl IntoIterator<Item = &'a Predicate>) -> Self {
        let mut requirements = Self::default();
        for predicate in predicates {
            predicate.collect_requirements(&mut requirements);
        }
        requirements
    }
}

/// One record's resolved values in a single context.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedRecord {
    pub id: String,
    /// Scalars in native JSON form; relationships as arrays of target UUID strings.
    pub values: Map<String, Value>,
    pub tags: Vec<String>,
    pub changed_at: HashMap<String, DateTime<Utc>>,
}

/// A bounded record list. `truncated` means the host stopped at its limit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordSet {
    pub records: Vec<ResolvedRecord>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CycleState {
    #[default]
    Clear,
    /// Record IDs on the cycle, starting and ending at the record.
    Cycle(Vec<String>),
    LimitReached,
}

/// Host-loaded related data, keyed as in [`Requirements`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Related {
    pub linked: HashMap<String, RecordSet>,
    pub referenced_by: HashMap<(String, String), RecordSet>,
    /// Other record IDs sharing each unique key.
    pub duplicates: HashMap<Vec<String>, Vec<String>>,
    pub cycles: HashMap<String, CycleState>,
}

pub struct Evaluation<'a> {
    pub subject: &'a ResolvedRecord,
    pub related: &'a Related,
    pub now: DateTime<Utc>,
}

/// Why a predicate does not hold.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Failure {
    pub message: String,
    /// Attributes of the checked record involved in the failure.
    pub attributes: Vec<String>,
    pub evidence: Value,
}

/// Evaluates a predicate against the subject record.
pub fn evaluate(predicate: &Predicate, input: &Evaluation<'_>) -> Result<(), Failure> {
    evaluate_on(predicate, input.subject, input).map_err(|(message, evidence)| Failure {
        message,
        attributes: predicate.subject_attributes(),
        evidence,
    })
}

type Outcome = Result<(), (String, Value)>;

fn present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(_) => true,
    }
}

fn evaluate_on(predicate: &Predicate, current: &ResolvedRecord, input: &Evaluation<'_>) -> Outcome {
    match predicate {
        Predicate::Required { attribute_code } => {
            if present(current.values.get(attribute_code)) {
                Ok(())
            } else {
                Err((
                    format!("'{attribute_code}' is required"),
                    json!({ "attribute_code": attribute_code }),
                ))
            }
        }
        Predicate::Stale {
            attribute_code,
            max_age_seconds,
        } => {
            let changed = current.changed_at.get(attribute_code);
            let stale = changed
                .is_none_or(|time| (input.now - *time).num_seconds() > *max_age_seconds as i64);
            if stale {
                Err((
                    format!("Attribute '{attribute_code}' is older than {max_age_seconds} seconds"),
                    json!({"attribute_code": attribute_code, "last_changed_at": changed, "max_age_seconds": max_age_seconds}),
                ))
            } else {
                Ok(())
            }
        }
        Predicate::HasTag { tag } => {
            if current.tags.iter().any(|item| item == tag) {
                Ok(())
            } else {
                Err((
                    format!("Record is missing required system tag '{tag}'"),
                    json!({ "tag": tag }),
                ))
            }
        }
        Predicate::MissingTag { tag } => {
            if current.tags.iter().any(|item| item == tag) {
                Err((
                    format!("Record has prohibited system tag '{tag}'"),
                    json!({ "tag": tag }),
                ))
            } else {
                Ok(())
            }
        }
        Predicate::Compare {
            attribute_code,
            op,
            other_attribute_code,
            subject_attribute_code,
            value,
        } => {
            let left = current.values.get(attribute_code);
            let right = if let Some(code) = other_attribute_code {
                current.values.get(code)
            } else if let Some(code) = subject_attribute_code {
                input.subject.values.get(code)
            } else {
                value.as_ref()
            };
            let right_label = compare_operand_label(
                other_attribute_code.as_deref(),
                subject_attribute_code.as_deref(),
                value.as_ref(),
            );
            let (Some(left), Some(right)) = (
                left.filter(|value| present(Some(value))),
                right.filter(|value| present(Some(value))),
            ) else {
                return Ok(());
            };
            let evidence =
                json!({ "attribute_code": attribute_code, "value": left, "compared_with": right });
            match compare(*op, left, right) {
                Some(true) => Ok(()),
                Some(false) => Err((
                    format!("'{attribute_code}' must be {} {right_label}", op.phrase()),
                    evidence,
                )),
                None => Err((
                    format!("'{attribute_code}' cannot be compared with {right_label}"),
                    evidence,
                )),
            }
        }
        Predicate::OneOf {
            attribute_code,
            values,
        } => match current.values.get(attribute_code) {
            Some(value)
                if present(Some(value))
                    && !values.iter().any(|allowed| same_value(allowed, value)) =>
            {
                Err((
                    format!("'{attribute_code}' must be one of {}", join_values(values)),
                    json!({ "attribute_code": attribute_code, "value": value }),
                ))
            }
            _ => Ok(()),
        },
        Predicate::RelativeDate {
            attribute_code,
            op,
            offset_days,
        } => {
            let Some(value) = current
                .values
                .get(attribute_code)
                .filter(|value| present(Some(value)))
            else {
                return Ok(());
            };
            let threshold = input.now + Duration::days(*offset_days);
            let holds = match value.as_str() {
                Some(text) => {
                    if let Some(date) = parse_date(text) {
                        Some(ordering_holds(*op, date.cmp(&threshold.date_naive())))
                    } else {
                        parse_datetime(text)
                            .map(|instant| ordering_holds(*op, instant.cmp(&threshold)))
                    }
                }
                None => None,
            };
            let relative = match offset_days {
                0 => "now".to_owned(),
                days if days > &0 => format!("{days} days from now"),
                days => format!("{} days ago", -days),
            };
            match holds {
                Some(true) => Ok(()),
                _ => Err((
                    format!("'{attribute_code}' must be {} {relative}", op.phrase()),
                    json!({ "attribute_code": attribute_code, "value": value, "threshold": threshold }),
                )),
            }
        }
        Predicate::Unique { attribute_codes } => {
            if attribute_codes
                .iter()
                .any(|code| !present(current.values.get(code)))
            {
                return Ok(());
            }
            match input.related.duplicates.get(attribute_codes) {
                Some(others) if !others.is_empty() => Err((
                    format!(
                        "Another record has the same {}",
                        attribute_codes
                            .iter()
                            .map(|code| format!("'{code}'"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    json!({ "attribute_codes": attribute_codes, "duplicate_record_ids": others }),
                )),
                _ => Ok(()),
            }
        }
        Predicate::Acyclic { relationship_code } => {
            match input.related.cycles.get(relationship_code) {
                Some(CycleState::Cycle(path)) => Err((
                    format!("'{relationship_code}' forms a cycle"),
                    json!({ "relationship_code": relationship_code, "cycle": path }),
                )),
                Some(CycleState::LimitReached) => Err((
                    format!(
                        "'{relationship_code}' could not be checked for cycles within {MAX_CYCLE_VISITS} records"
                    ),
                    json!({ "relationship_code": relationship_code, "limit": MAX_CYCLE_VISITS }),
                )),
                _ => Ok(()),
            }
        }
        Predicate::Linked {
            relationship_code,
            quantifier,
            predicate,
        } => evaluate_linked(relationship_code, *quantifier, predicate, input),
        Predicate::ReferencedBy {
            blueprint_code,
            relationship_code,
            predicate,
            min,
            max,
        } => evaluate_referenced_by(
            blueprint_code,
            relationship_code,
            predicate.as_deref(),
            *min,
            *max,
            input,
        ),
        Predicate::AllOf { predicates } => {
            for predicate in predicates {
                evaluate_on(predicate, current, input)?;
            }
            Ok(())
        }
        Predicate::AnyOf { predicates } => {
            let mut messages = Vec::with_capacity(predicates.len());
            for predicate in predicates {
                match evaluate_on(predicate, current, input) {
                    Ok(()) => return Ok(()),
                    Err((message, _)) => messages.push(message),
                }
            }
            Err((
                format!("None of the alternatives hold: {}", messages.join("; or ")),
                json!({ "alternatives": messages }),
            ))
        }
    }
}

fn evaluate_linked(
    relationship_code: &str,
    quantifier: Quantifier,
    predicate: &Predicate,
    input: &Evaluation<'_>,
) -> Outcome {
    let empty = RecordSet::default();
    let set = input
        .related
        .linked
        .get(relationship_code)
        .unwrap_or(&empty);
    if set.truncated {
        return Err((
            format!(
                "'{relationship_code}' has more than {MAX_LINKED_RECORDS} linked records to check"
            ),
            json!({ "relationship_code": relationship_code, "limit": MAX_LINKED_RECORDS }),
        ));
    }
    let mut matching = Vec::new();
    let mut failing = Vec::new();
    let mut first_failure = None;
    for record in &set.records {
        match evaluate_on(predicate, record, input) {
            Ok(()) => matching.push(record.id.clone()),
            Err((message, _)) => {
                first_failure.get_or_insert(message);
                failing.push(record.id.clone());
            }
        }
    }
    let result = match quantifier {
        Quantifier::All if !failing.is_empty() => Some(format!(
            "Every '{relationship_code}' record must satisfy the check: {}",
            first_failure.unwrap_or_else(|| describe_predicate(predicate))
        )),
        Quantifier::Any if matching.is_empty() => Some(format!(
            "At least one '{relationship_code}' record must satisfy the check: {}",
            describe_predicate(predicate)
        )),
        Quantifier::None if !matching.is_empty() => Some(format!(
            "No '{relationship_code}' record may satisfy: {}",
            describe_predicate(predicate)
        )),
        _ => None,
    };
    match result {
        None => Ok(()),
        Some(message) => Err((
            message,
            json!({
                "relationship_code": relationship_code,
                "quantifier": quantifier,
                "failing_record_ids": if quantifier == Quantifier::None { &matching } else { &failing },
            }),
        )),
    }
}

fn evaluate_referenced_by(
    blueprint_code: &str,
    relationship_code: &str,
    predicate: Option<&Predicate>,
    min: Option<u32>,
    max: Option<u32>,
    input: &Evaluation<'_>,
) -> Outcome {
    let key = (blueprint_code.to_owned(), relationship_code.to_owned());
    let empty = RecordSet::default();
    let set = input.related.referenced_by.get(&key).unwrap_or(&empty);
    if set.truncated {
        return Err((
            format!(
                "More than {MAX_REFERENCING_RECORDS} '{blueprint_code}' records reference this one; the check cannot be evaluated"
            ),
            json!({ "blueprint_code": blueprint_code, "relationship_code": relationship_code, "limit": MAX_REFERENCING_RECORDS }),
        ));
    }
    let matching: Vec<_> = set
        .records
        .iter()
        .filter(|record| {
            predicate.is_none_or(|predicate| evaluate_on(predicate, record, input).is_ok())
        })
        .map(|record| record.id.clone())
        .collect();
    let count = matching.len() as u32;
    let what = predicate
        .map(|predicate| format!(" matching {}", describe_predicate(predicate)))
        .unwrap_or_default();
    let failure = match (min, max) {
        (_, Some(0)) if count > 0 => Some(format!(
            "No '{blueprint_code}' record{what} may reference this record through '{relationship_code}' (found {count})"
        )),
        (_, Some(max)) if count > max => Some(format!(
            "At most {max} '{blueprint_code}' records{what} may reference this record through '{relationship_code}' (found {count})"
        )),
        (Some(min), _) if count < min => Some(format!(
            "At least {min} '{blueprint_code}' records{what} must reference this record through '{relationship_code}' (found {count})"
        )),
        _ => None,
    };
    match failure {
        None => Ok(()),
        Some(message) => Err((
            message,
            json!({ "blueprint_code": blueprint_code, "relationship_code": relationship_code, "count": count, "min": min, "max": max, "matching_record_ids": matching }),
        )),
    }
}

/// A short description of what a predicate requires, used in messages.
pub fn describe_predicate(predicate: &Predicate) -> String {
    match predicate {
        Predicate::Required { attribute_code } => format!("'{attribute_code}' is set"),
        Predicate::Stale {
            attribute_code,
            max_age_seconds,
        } => format!("'{attribute_code}' changed within {max_age_seconds} seconds"),
        Predicate::HasTag { tag } => format!("tag '{tag}'"),
        Predicate::MissingTag { tag } => format!("no tag '{tag}'"),
        Predicate::Compare {
            attribute_code,
            op,
            other_attribute_code,
            subject_attribute_code,
            value,
        } => {
            let right = compare_operand_label(
                other_attribute_code.as_deref(),
                subject_attribute_code.as_deref(),
                value.as_ref(),
            );
            format!("'{attribute_code}' {} {right}", op.phrase())
        }
        Predicate::OneOf {
            attribute_code,
            values,
        } => format!("'{attribute_code}' in {}", join_values(values)),
        Predicate::RelativeDate {
            attribute_code,
            op,
            offset_days,
        } => format!(
            "'{attribute_code}' {} now {:+} days",
            op.phrase(),
            offset_days
        ),
        Predicate::Unique { attribute_codes } => format!("unique {}", attribute_codes.join(", ")),
        Predicate::Linked {
            relationship_code, ..
        } => format!("linked '{relationship_code}' records"),
        Predicate::ReferencedBy { blueprint_code, .. } => {
            format!("referencing '{blueprint_code}' records")
        }
        Predicate::Acyclic { relationship_code } => format!("no '{relationship_code}' cycle"),
        Predicate::AllOf { predicates } => predicates
            .iter()
            .map(describe_predicate)
            .collect::<Vec<_>>()
            .join(" and "),
        Predicate::AnyOf { predicates } => predicates
            .iter()
            .map(describe_predicate)
            .collect::<Vec<_>>()
            .join(" or "),
    }
}

/// How messages name the right-hand side of a `compare` predicate.
fn compare_operand_label(
    other_attribute_code: Option<&str>,
    subject_attribute_code: Option<&str>,
    value: Option<&Value>,
) -> String {
    match (other_attribute_code, subject_attribute_code, value) {
        (Some(code), ..) => format!("'{code}'"),
        (None, Some(code), _) => format!("'{code}' of this record"),
        (None, None, value) => value.map(Value::to_string).unwrap_or_default(),
    }
}

fn join_values(values: &[Value]) -> String {
    values
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn ordering_holds(op: CompareOp, ordering: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::*;
    match op {
        CompareOp::Eq => ordering == Equal,
        CompareOp::Ne => ordering != Equal,
        CompareOp::Lt => ordering == Less,
        CompareOp::Lte => ordering != Greater,
        CompareOp::Gt => ordering == Greater,
        CompareOp::Gte => ordering != Less,
        CompareOp::Disjoint => false,
    }
}

pub(super) fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

pub(super) fn parse_datetime(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

/// Whether two stored values are the same value: `1` and `1.0` are one number
/// in JSON Schema and to a person, although they serialize differently.
pub(super) fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => {
            compare_numbers(left, right) == Some(std::cmp::Ordering::Equal)
        }
        _ => left == right,
    }
}

/// Orders two numbers. Integers compare exactly, since a float cannot hold
/// every one of them.
fn compare_numbers(left: &Number, right: &Number) -> Option<std::cmp::Ordering> {
    match (left.as_i64(), right.as_i64()) {
        (Some(left), Some(right)) => Some(left.cmp(&right)),
        _ => left.as_f64()?.partial_cmp(&right.as_f64()?),
    }
}

/// Compares two present values. `None` means the values are not comparable
/// with the operator.
fn compare(op: CompareOp, left: &Value, right: &Value) -> Option<bool> {
    match (left, right) {
        (Value::Array(left), Value::Array(right)) => {
            let left: HashSet<_> = left.iter().map(Value::to_string).collect();
            let right: HashSet<_> = right.iter().map(Value::to_string).collect();
            match op {
                CompareOp::Eq => Some(left == right),
                CompareOp::Ne => Some(left != right),
                CompareOp::Disjoint => Some(left.is_disjoint(&right)),
                _ => None,
            }
        }
        (Value::Number(left), Value::Number(right)) if op != CompareOp::Disjoint => {
            Some(ordering_holds(op, compare_numbers(left, right)?))
        }
        (Value::String(left), Value::String(right)) if op != CompareOp::Disjoint => {
            if let (Some(left), Some(right)) = (parse_date(left), parse_date(right)) {
                return Some(ordering_holds(op, left.cmp(&right)));
            }
            if let (Some(left), Some(right)) = (parse_datetime(left), parse_datetime(right)) {
                return Some(ordering_holds(op, left.cmp(&right)));
            }
            match op {
                CompareOp::Eq => Some(left == right),
                CompareOp::Ne => Some(left != right),
                _ => None,
            }
        }
        (left, right) => match op {
            CompareOp::Eq if std::mem::discriminant(left) == std::mem::discriminant(right) => {
                Some(left == right)
            }
            CompareOp::Ne if std::mem::discriminant(left) == std::mem::discriminant(right) => {
                Some(left != right)
            }
            _ => None,
        },
    }
}
