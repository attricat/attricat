//! Checking that a predicate is well formed and fits its attributes.

use super::*;

#[derive(Clone, Copy)]
struct Scope<'a> {
    current: Option<&'a dyn AttributeTypes>,
    subject: Option<&'a dyn AttributeTypes>,
    nested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Number,
    Date,
    Datetime,
    Set,
    Text,
    Boolean,
    Other,
    File,
}

impl Category {
    fn of(value_type: ValueType) -> Self {
        match value_type {
            ValueType::Number | ValueType::Integer => Self::Number,
            ValueType::Date => Self::Date,
            ValueType::Datetime => Self::Datetime,
            ValueType::Relationship => Self::Set,
            ValueType::String => Self::Text,
            ValueType::Boolean => Self::Boolean,
            ValueType::File => Self::File,
            ValueType::Time | ValueType::Json | ValueType::OwnedRecords => Self::Other,
        }
    }

    fn is_orderable(self) -> bool {
        matches!(self, Self::Number | Self::Date | Self::Datetime)
    }
}

/// Strictly validates one predicate. Pass `attributes` when the record's
/// attribute types are known; unknown codes are then rejected.
pub fn validate_predicate(
    predicate: &Predicate,
    attributes: Option<&dyn AttributeTypes>,
    usage: Usage,
) -> Result<(), PredicateError> {
    let mut nodes = 0;
    walk(
        predicate,
        Scope {
            current: attributes,
            subject: None,
            nested: false,
        },
        1,
        &mut nodes,
        usage,
    )
}

/// Validates a check list: unique codes, bounded size and valid predicates.
pub fn validate_checks(
    checks: &[Check],
    attributes: Option<&dyn AttributeTypes>,
    usage: Usage,
    max: usize,
) -> Result<(), String> {
    if checks.len() > max {
        return Err(format!("at most {max} checks are allowed"));
    }
    let mut codes = HashSet::new();
    for check in checks {
        if !crate::is_valid_code(&check.code) || check.code.len() > MAX_CHECK_CODE_LENGTH {
            return Err(format!("invalid check code '{}'", check.code));
        }
        if !codes.insert(check.code.as_str()) {
            return Err(format!("duplicate check code '{}'", check.code));
        }
        if let Some(message) = &check.message
            && (message.trim().is_empty() || message.chars().count() > MAX_MESSAGE_LENGTH)
        {
            return Err(format!(
                "check '{}' message must be 1-{MAX_MESSAGE_LENGTH} characters",
                check.code
            ));
        }
        validate_predicate(&check.predicate, attributes, usage)
            .map_err(|message| format!("check '{}': {message}", check.code))?;
    }
    Ok(())
}

fn walk(
    predicate: &Predicate,
    scope: Scope<'_>,
    depth: usize,
    nodes: &mut usize,
    usage: Usage,
) -> Result<(), PredicateError> {
    *nodes += 1;
    if depth > MAX_DEPTH {
        return Err(format!("predicates can be nested at most {MAX_DEPTH} deep").into());
    }
    if *nodes > MAX_NODES {
        return Err(format!("a predicate can have at most {MAX_NODES} parts").into());
    }
    let rules_only = |name: &str| -> Result<(), PredicateError> {
        if usage == Usage::Enforced {
            Err(format!(
                "'{name}' is not safe for synchronous evaluation and is only available in rules that report findings"
            ).into())
        } else if scope.nested {
            Err(format!("'{name}' cannot be used on linked records").into())
        } else {
            Ok(())
        }
    };
    match predicate {
        Predicate::Required { attribute_code } => {
            attribute(scope.current, attribute_code)?;
        }
        Predicate::Stale {
            attribute_code,
            max_age_seconds,
        } => {
            rules_only("stale")?;
            attribute(scope.current, attribute_code)?;
            if !(1..=MAX_STALE_AGE_SECONDS).contains(max_age_seconds) {
                return Err(format!(
                    "stale max_age_seconds must be between 1 and {MAX_STALE_AGE_SECONDS}"
                )
                .into());
            }
        }
        Predicate::HasTag { tag } | Predicate::MissingTag { tag } => {
            if tag.trim().is_empty() || tag.len() > MAX_TAG_LENGTH {
                return Err(format!(
                    "tag must be a non-empty string no longer than {MAX_TAG_LENGTH} bytes"
                )
                .into());
            }
        }
        Predicate::Compare {
            attribute_code,
            op,
            other_attribute_code,
            subject_attribute_code,
            value,
        } => validate_compare(
            scope,
            attribute_code,
            *op,
            other_attribute_code.as_deref(),
            subject_attribute_code.as_deref(),
            value.as_ref(),
        )?,
        Predicate::OneOf {
            attribute_code,
            values,
        } => {
            let kind = attribute(scope.current, attribute_code)?.map(Category::of);
            if matches!(kind, Some(Category::Set | Category::File)) {
                return Err("one_of does not apply to relationship or file attributes".into());
            }
            if values.is_empty() || values.len() > MAX_ONE_OF_VALUES {
                return Err(format!("one_of needs 1-{MAX_ONE_OF_VALUES} values").into());
            }
            for value in values {
                literal(value, kind, CompareOp::Eq)?;
            }
        }
        Predicate::RelativeDate {
            attribute_code,
            op,
            offset_days,
        } => {
            let kind = attribute(scope.current, attribute_code)?.map(Category::of);
            if kind.is_some_and(|kind| !matches!(kind, Category::Date | Category::Datetime)) {
                return Err("relative_date needs a date or datetime attribute".into());
            }
            if !op.is_ordering() {
                return Err("relative_date op must be lt, lte, gt or gte".into());
            }
            if !(-MAX_OFFSET_DAYS..=MAX_OFFSET_DAYS).contains(offset_days) {
                return Err(format!(
                    "offset_days must be between -{MAX_OFFSET_DAYS} and {MAX_OFFSET_DAYS}"
                )
                .into());
            }
        }
        Predicate::Unique { attribute_codes } => {
            rules_only("unique")?;
            if attribute_codes.is_empty() || attribute_codes.len() > MAX_UNIQUE_ATTRIBUTES {
                return Err(
                    format!("unique needs 1-{MAX_UNIQUE_ATTRIBUTES} attribute codes").into(),
                );
            }
            let mut seen = HashSet::new();
            for code in attribute_codes {
                if !seen.insert(code) {
                    return Err(format!("duplicate unique attribute '{code}'").into());
                }
                if attribute(scope.current, code)?
                    .map(Category::of)
                    .is_some_and(|kind| {
                        matches!(kind, Category::Set | Category::File | Category::Other)
                    })
                {
                    return Err(
                        "unique keys must be string, number, boolean or date attributes".into(),
                    );
                }
            }
        }
        Predicate::Acyclic { relationship_code } => {
            rules_only("acyclic")?;
            relationship(scope.current, relationship_code)?;
        }
        Predicate::Linked {
            relationship_code,
            predicate,
            ..
        } => {
            if scope.nested {
                return Err("linked predicates follow one relationship hop only".into());
            }
            relationship(scope.current, relationship_code)?;
            walk_nested(predicate, scope, depth, nodes, usage)?;
        }
        Predicate::ReferencedBy {
            blueprint_code,
            relationship_code,
            predicate,
            min,
            max,
        } => {
            if scope.nested {
                return Err("referenced_by follows one relationship hop only".into());
            }
            validate_referenced_by(blueprint_code, relationship_code, *min, *max)?;
            if let Some(predicate) = predicate {
                walk_nested(predicate, scope, depth, nodes, usage)?;
            }
        }
        Predicate::AllOf { predicates } | Predicate::AnyOf { predicates } => {
            if predicates.is_empty() || predicates.len() > MAX_BRANCHES {
                return Err(format!("all_of and any_of need 1-{MAX_BRANCHES} predicates").into());
            }
            for predicate in predicates {
                walk(predicate, scope, depth + 1, nodes, usage)?;
            }
        }
    }
    Ok(())
}

fn validate_compare(
    scope: Scope<'_>,
    attribute_code: &str,
    op: CompareOp,
    other_attribute_code: Option<&str>,
    subject_attribute_code: Option<&str>,
    value: Option<&Value>,
) -> Result<(), PredicateError> {
    let left = attribute(scope.current, attribute_code)?.map(Category::of);
    let operands = usize::from(other_attribute_code.is_some())
        + usize::from(subject_attribute_code.is_some())
        + usize::from(value.is_some());
    if operands != 1 {
        return Err(
            "compare needs exactly one of other_attribute_code, subject_attribute_code or value"
                .into(),
        );
    }
    if subject_attribute_code.is_some() && !scope.nested {
        return Err(
            "subject_attribute_code is only available inside linked or referenced_by".into(),
        );
    }
    let right = if let Some(code) = other_attribute_code {
        if code == attribute_code {
            return Err("compare needs two different attributes".into());
        }
        attribute(scope.current, code)?.map(Category::of)
    } else if let Some(code) = subject_attribute_code {
        attribute(scope.subject, code)?.map(Category::of)
    } else {
        None
    };
    for side in [left, right].into_iter().flatten() {
        if side == Category::File {
            return Err("file attributes cannot be compared".into());
        }
        if op.is_ordering() && !side.is_orderable() {
            return Err(
                format!("'{}' orders only numbers, dates and datetimes", op.as_str()).into(),
            );
        }
        if op == CompareOp::Disjoint && side != Category::Set {
            return Err("'disjoint' compares relationship attributes only".into());
        }
    }
    if let (Some(left), Some(right)) = (left, right)
        && left != right
    {
        return Err(format!(
            "'{attribute_code}' and the compared attribute have incompatible types"
        )
        .into());
    }
    if let Some(value) = value {
        literal(value, left, op)?;
    }
    Ok(())
}

fn validate_referenced_by(
    blueprint_code: &str,
    relationship_code: &str,
    min: Option<u32>,
    max: Option<u32>,
) -> Result<(), PredicateError> {
    for code in [blueprint_code, relationship_code] {
        if !crate::is_valid_code(code) {
            return Err(format!("invalid code '{code}'").into());
        }
    }
    match (min, max) {
        (None, None) => return Err("referenced_by needs min, max or both".into()),
        (Some(min), Some(max)) if min > max => {
            return Err("referenced_by min cannot exceed max".into());
        }
        _ => {}
    }
    if [min, max]
        .into_iter()
        .flatten()
        .any(|bound| bound as usize > MAX_REFERENCING_RECORDS)
    {
        return Err(format!("referenced_by bounds cannot exceed {MAX_REFERENCING_RECORDS}").into());
    }
    Ok(())
}

fn walk_nested(
    predicate: &Predicate,
    scope: Scope<'_>,
    depth: usize,
    nodes: &mut usize,
    usage: Usage,
) -> Result<(), PredicateError> {
    walk(
        predicate,
        Scope {
            current: None,
            subject: scope.current,
            nested: true,
        },
        depth + 1,
        nodes,
        usage,
    )
}

fn attribute(
    types: Option<&dyn AttributeTypes>,
    code: &str,
) -> Result<Option<ValueType>, PredicateError> {
    if !crate::is_valid_code(code) {
        return Err(format!("invalid attribute code '{code}'").into());
    }
    match types {
        None => Ok(None),
        Some(types) => types
            .attribute_type(code)
            .ok_or_else(|| PredicateError::UnknownAttribute(code.to_owned())),
    }
}

fn relationship(types: Option<&dyn AttributeTypes>, code: &str) -> Result<(), PredicateError> {
    match attribute(types, code)? {
        Some(value_type) if value_type != ValueType::Relationship => {
            Err(format!("'{code}' is not a relationship attribute").into())
        }
        _ => Ok(()),
    }
}

fn literal(value: &Value, kind: Option<Category>, op: CompareOp) -> Result<(), PredicateError> {
    let valid = match (kind, value) {
        (_, Value::Null | Value::Array(_) | Value::Object(_)) => false,
        (Some(Category::Set | Category::File), _) => false,
        (Some(Category::Number), Value::Number(_)) => true,
        (Some(Category::Date), Value::String(text)) => parse_date(text).is_some(),
        (Some(Category::Datetime), Value::String(text)) => parse_datetime(text).is_some(),
        (Some(Category::Text), Value::String(_)) => true,
        (Some(Category::Boolean), Value::Bool(_)) => true,
        (Some(Category::Other), _) => !op.is_ordering(),
        (Some(_), _) => false,
        (None, Value::Number(_)) => true,
        (None, Value::String(text)) => {
            !op.is_ordering() || parse_date(text).is_some() || parse_datetime(text).is_some()
        }
        (None, Value::Bool(_)) => !op.is_ordering(),
    };
    if valid {
        Ok(())
    } else {
        Err(format!("value {value} does not match the attribute type").into())
    }
}
