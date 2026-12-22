//! Cell renderers, field editors and form assists a contribution declares.

use super::*;

/// A client contribution is either a namespaced full page or an embedded view
/// at a host-owned outlet. The host never accepts arbitrary route paths or DOM
/// selectors from an extension.
/// How the host shows an attribute value in an Explorer table column that
/// names this cell. The host renders it; no extension code runs per cell.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CellDeclaration {
    /// Scalar value types a column using this cell may show.
    pub value_types: Vec<String>,
    /// Props a table column may pass, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, CellProp>,
    pub display: CellDisplay,
}

/// The type of a value a table column passes as a cell prop.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CellProp {
    Integer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<i64>,
    },
    String {
        max_length: u32,
    },
}

/// A host-owned way to show a value. Each setting is a literal or names a
/// prop the column passes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CellDisplay {
    /// Each numeric value in the viewer's locale, right-aligned, with a fixed
    /// number of decimal places and a unit when given.
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        precision: Option<CellSetting<u32>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<CellSetting<String>>,
    },
}

/// A display setting: a literal, or the value of a declared prop.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "CellSetting_{T}")]
pub enum CellSetting<T> {
    Prop(CellPropReference),
    Value(T),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CellPropReference {
    pub prop: String,
}

/// Checks a cell's or editor's scalar value types and its declared props.
fn validate_value_types_and_props(
    value_types: &[String],
    props: &BTreeMap<String, CellProp>,
) -> Result<(), String> {
    if value_types.is_empty() {
        return Err("requires value types".into());
    }
    let mut seen = HashSet::new();
    for value_type in value_types {
        let parsed = ValueType::parse(value_type).filter(|parsed| parsed.is_scalar());
        if parsed.is_none() || !seen.insert(value_type) {
            return Err(format!(
                "has an unsupported or repeated value type '{value_type}'"
            ));
        }
    }
    if props.len() > MAX_CELL_PROPS {
        return Err(format!("declares more than {MAX_CELL_PROPS} props"));
    }
    for (name, prop) in props {
        if !valid_cell_prop_name(name) {
            return Err(format!("has an invalid prop name '{name}'"));
        }
        let valid = match prop {
            CellProp::Integer { minimum, maximum } => minimum
                .zip(*maximum)
                .is_none_or(|(minimum, maximum)| minimum <= maximum),
            CellProp::String { max_length } => {
                (1..=MAX_CELL_STRING_PROP_CHARS).contains(max_length)
            }
        };
        if !valid {
            return Err(format!("has invalid bounds for prop '{name}'"));
        }
    }
    Ok(())
}

/// Checks the props a blueprint passes to a cell or editor against the props
/// it declares.
fn validate_passed_props(
    declared: &BTreeMap<String, CellProp>,
    props: &Value,
) -> Result<(), String> {
    let props = match props {
        Value::Null => return Ok(()),
        Value::Object(props) => props,
        _ => return Err("props must be an object".into()),
    };
    for (name, value) in props {
        let valid = match declared.get(name) {
            None => return Err(format!("prop '{name}' is not declared")),
            Some(CellProp::Integer { minimum, maximum }) => value.as_i64().is_some_and(|value| {
                minimum.is_none_or(|minimum| value >= minimum)
                    && maximum.is_none_or(|maximum| value <= maximum)
            }),
            Some(CellProp::String { max_length }) => value.as_str().is_some_and(|value| {
                !value.trim().is_empty() && value.chars().count() <= *max_length as usize
            }),
        };
        if !valid {
            return Err(format!(
                "prop '{name}' is outside its declared type or bounds"
            ));
        }
    }
    Ok(())
}

impl CellDeclaration {
    pub(super) fn validate(&self) -> Result<(), String> {
        validate_value_types_and_props(&self.value_types, &self.props)?;
        match &self.display {
            CellDisplay::Number { precision, unit } => {
                if !self
                    .value_types
                    .iter()
                    .all(|value_type| matches!(value_type.as_str(), "number" | "integer"))
                {
                    return Err(
                        "shows numbers, so its value types must be number or integer".into(),
                    );
                }
                match precision {
                    Some(CellSetting::Value(precision)) if *precision > MAX_CELL_PRECISION => {
                        return Err(format!("precision exceeds {MAX_CELL_PRECISION}"));
                    }
                    Some(CellSetting::Prop(reference)) => {
                        let bounded = matches!(
                            self.props.get(&reference.prop),
                            Some(CellProp::Integer { minimum: Some(minimum), maximum: Some(maximum) })
                                if *minimum >= 0 && *maximum <= i64::from(MAX_CELL_PRECISION)
                        );
                        if !bounded {
                            return Err(format!(
                                "precision must name an integer prop bounded to 0-{MAX_CELL_PRECISION}"
                            ));
                        }
                    }
                    _ => {}
                }
                match unit {
                    Some(CellSetting::Value(unit))
                        if unit.trim().is_empty() || unit.chars().count() > MAX_CELL_UNIT_CHARS =>
                    {
                        return Err(format!("unit must have 1-{MAX_CELL_UNIT_CHARS} characters"));
                    }
                    Some(CellSetting::Prop(reference)) => {
                        let bounded = matches!(
                            self.props.get(&reference.prop),
                            Some(CellProp::String { max_length })
                                if *max_length as usize <= MAX_CELL_UNIT_CHARS
                        );
                        if !bounded {
                            return Err(format!(
                                "unit must name a string prop of at most {MAX_CELL_UNIT_CHARS} characters"
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Checks the props a table column passes against this declaration.
    pub fn validate_props(&self, props: &Value) -> Result<(), String> {
        validate_passed_props(&self.props, props)
    }
}

/// An input control a blueprint field may use in place of the default one
/// for its value type. The extension's native UI draws it with UI kit
/// components; the host owns the label, errors and saving.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditorDeclaration {
    /// Scalar value types a field using this editor may have.
    pub value_types: Vec<String>,
    /// Props a blueprint field may pass, by name, typed like cell props.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, CellProp>,
}

impl EditorDeclaration {
    pub(super) fn validate(&self) -> Result<(), String> {
        validate_value_types_and_props(&self.value_types, &self.props)
    }

    /// Checks the props a blueprint field passes against this declaration.
    pub fn validate_props(&self, props: &Value) -> Result<(), String> {
        validate_passed_props(&self.props, props)
    }
}

/// A form assist: the fields of an open record form it watches, the fields
/// it may propose values for, and the server command the host calls when a
/// watched field changes. The host owns the form; proposals are unsaved
/// changes the user can keep or replace.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FormAssistDeclaration {
    /// The `server.commands` command the host calls.
    pub command: String,
    /// Attribute codes whose changes call the command.
    pub watch: Vec<String>,
    /// Attribute codes the command may propose values for.
    pub proposes: Vec<String>,
}

impl FormAssistDeclaration {
    pub(super) fn validate(&self) -> Result<(), String> {
        for (label, codes) in [("watch", &self.watch), ("proposes", &self.proposes)] {
            if codes.is_empty() || codes.len() > MAX_FORM_ASSIST_FIELDS {
                return Err(format!(
                    "{label} must name 1 to {MAX_FORM_ASSIST_FIELDS} attribute codes"
                ));
            }
            let mut seen = HashSet::new();
            for code in codes {
                if !valid_cell_prop_name(code) || !seen.insert(code) {
                    return Err(format!(
                        "{label} has an invalid or repeated attribute code '{code}'"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Cell prop names follow attribute codes: lowercase snake case.
fn valid_cell_prop_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_EXTENSION_IDENTIFIER_BYTES
        && bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}
