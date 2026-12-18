//! Which attributes a CSV column can fill, the mapping suggested from a
//! file's headers, and the checks a submitted mapping must pass.

use std::collections::{BTreeMap, HashSet};

use attricat_domain::attribute_options::ContextEditable;
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::model::{
    Attribute, CSV_CONTEXT_SEPARATOR, RecordImportColumn, RecordImportMapping, RelationshipMatch,
};
use attricat_domain::value_type::ValueType;

use super::cells::{choices, plain_label};
use crate::repository::structural_constraints::EnforcedUniqueKey;

/// An attribute a column can write, with the names a header may give it.
#[derive(Clone, Debug)]
pub struct ImportAttribute {
    pub code: String,
    /// The attribute's name in every language the workspace translates it
    /// to, and as written.
    pub names: Vec<String>,
    pub value_type: ValueType,
    /// Whether values can be written in contexts other than the default.
    pub contextual: bool,
    /// A string attribute's enum codes with their labels.
    pub choices: Vec<(String, Vec<String>)>,
    /// For a relationship, the blueprints it links to; empty means any.
    pub target_codes: Vec<String>,
}

impl ImportAttribute {
    /// The attribute when clients write its values: every value type but
    /// files and owned records, and not values the server generates or
    /// that only movements change.
    pub fn from_attribute(attribute: &Attribute, names: Vec<String>) -> Option<Self> {
        let writable = attribute.value_type.holds_values()
            && attribute.value_type != ValueType::File
            && attribute.generated.is_none()
            && attribute.balance.is_none();
        writable.then(|| Self {
            code: attribute.code.clone(),
            names,
            value_type: attribute.value_type,
            contextual: attribute.context_editable == ContextEditable::All,
            choices: if attribute.value_type == ValueType::String {
                choices(attribute.value_schema.as_ref())
            } else {
                Vec::new()
            },
            target_codes: attribute.declared_target_codes(),
        })
    }

    pub fn is_relationship(&self) -> bool {
        self.value_type == ValueType::Relationship
    }
}

/// The header an export writes for an attribute in a context, which the
/// suggestions map back to it: the code, followed by `@` and the context
/// code outside the default context.
pub fn column_header(attribute_code: &str, context_code: Option<&str>) -> String {
    match context_code {
        Some(context) if context != DEFAULT_CONTEXT_CODE => {
            format!("{attribute_code}{CSV_CONTEXT_SEPARATOR}{context}")
        }
        _ => attribute_code.to_owned(),
    }
}

/// A header or name compared without case, accents, spacing or punctuation,
/// so `Data wydania`, `data_wydania` and `DATA-WYDANIA` are the same.
pub fn comparable(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut gap = false;
    for ch in plain_label(text).chars().flat_map(char::to_lowercase) {
        let ch = fold_accent(ch);
        if ch.is_alphanumeric() {
            if gap && !folded.is_empty() {
                folded.push('_');
            }
            gap = false;
            folded.push(ch);
        } else {
            gap = true;
        }
    }
    folded
}

/// The letter without its accent, for the letters of Polish and the most
/// common Western European ones.
fn fold_accent(ch: char) -> char {
    match ch {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
        'ś' | 'š' | 'ß' => 's',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ř' => 'r',
        'ť' => 't',
        'ď' => 'd',
        other => other,
    }
}

/// The mapping a file's headers suggest: each header that names an
/// attribute's code or name, optionally followed by `@` and a context code,
/// fills that attribute in that context. Each attribute and context is
/// filled from the first column that names it; other columns are ignored.
/// `relationship_match` gives a relationship's default way of naming
/// targets.
pub fn suggest(
    header: &[String],
    attributes: &[ImportAttribute],
    contexts: &[String],
    relationship_match: impl Fn(&ImportAttribute) -> RelationshipMatch,
) -> RecordImportMapping {
    let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
    // Codes win over names, and earlier attributes over later ones.
    for (index, attribute) in attributes.iter().enumerate() {
        by_name.entry(comparable(&attribute.code)).or_insert(index);
    }
    for (index, attribute) in attributes.iter().enumerate() {
        for name in &attribute.names {
            by_name.entry(comparable(name)).or_insert(index);
        }
    }
    let contexts: BTreeMap<String, &String> = contexts
        .iter()
        .map(|context| (comparable(context), context))
        .collect();
    let mut taken = HashSet::new();
    let mut columns = Vec::new();
    for (column, text) in header.iter().enumerate() {
        let (name, context) = match text.rsplit_once(CSV_CONTEXT_SEPARATOR) {
            Some((name, context))
                if contexts.contains_key(&comparable(context))
                    && by_name.contains_key(&comparable(name)) =>
            {
                (name, contexts.get(&comparable(context)).copied())
            }
            _ => (text.as_str(), None),
        };
        let Some(&index) = by_name.get(&comparable(name)) else {
            continue;
        };
        let attribute = &attributes[index];
        let context = context.filter(|context| context.as_str() != DEFAULT_CONTEXT_CODE);
        if context.is_some() && !attribute.contextual {
            continue;
        }
        if !taken.insert((index, context)) {
            continue;
        }
        columns.push(RecordImportColumn {
            column,
            attribute_code: attribute.code.clone(),
            context_code: context.cloned(),
            relationship_match: attribute
                .is_relationship()
                .then(|| relationship_match(attribute)),
        });
    }
    RecordImportMapping {
        columns,
        update_key: None,
    }
}

/// Why a mapping cannot be used with a file of `column_count` columns.
pub fn check_mapping(
    mapping: &RecordImportMapping,
    column_count: usize,
    attributes: &[ImportAttribute],
    contexts: &[String],
    unique_keys: &[EnforcedUniqueKey],
) -> Result<(), String> {
    if mapping.columns.is_empty() {
        return Err("map at least one column".to_owned());
    }
    let mut columns = HashSet::new();
    let mut targets = HashSet::new();
    for column in &mapping.columns {
        if column.column >= column_count {
            return Err(format!("the file has no column {}", column.column));
        }
        if !columns.insert(column.column) {
            return Err(format!("column {} is mapped twice", column.column));
        }
        let attribute = attributes
            .iter()
            .find(|attribute| attribute.code == column.attribute_code)
            .ok_or_else(|| {
                format!(
                    "'{}' is not an attribute a column can fill",
                    column.attribute_code
                )
            })?;
        let context = column
            .context_code
            .as_deref()
            .filter(|context| *context != DEFAULT_CONTEXT_CODE);
        if let Some(context) = context {
            if !contexts.iter().any(|known| known == context) {
                return Err(format!("context '{context}' does not exist"));
            }
            if !attribute.contextual {
                return Err(format!(
                    "'{}' is written in the default context only",
                    attribute.code
                ));
            }
        }
        if !targets.insert((attribute.code.as_str(), context)) {
            return Err(format!(
                "two columns fill '{}' in the same context",
                attribute.code
            ));
        }
        if attribute.is_relationship() != column.relationship_match.is_some() {
            return Err(format!(
                "relationship_match is required for relationships only ('{}')",
                attribute.code
            ));
        }
    }
    if let Some(update_key) = &mapping.update_key {
        let key = unique_keys
            .iter()
            .find(|key| &key.code == update_key)
            .ok_or_else(|| format!("unique key '{update_key}' does not exist"))?;
        for code in &key.attributes {
            let mapped = mapping.columns.iter().any(|column| {
                &column.attribute_code == code
                    && column
                        .context_code
                        .as_deref()
                        .is_none_or(|context| context == DEFAULT_CONTEXT_CODE)
            });
            if !mapped {
                return Err(format!(
                    "unique key '{update_key}' needs a column for '{code}' in the default context"
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attribute(code: &str, names: &[&str], value_type: ValueType) -> ImportAttribute {
        ImportAttribute {
            code: code.to_owned(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            value_type,
            contextual: true,
            choices: Vec::new(),
            target_codes: Vec::new(),
        }
    }

    fn attributes() -> Vec<ImportAttribute> {
        vec![
            attribute("title", &["Title", "Tytuł"], ValueType::String),
            attribute(
                "release_date",
                &["{{Release date}}", "Data wydania"],
                ValueType::Date,
            ),
            attribute("brand", &["Brand", "Marka"], ValueType::Relationship),
            ImportAttribute {
                contextual: false,
                ..attribute("sku", &["SKU"], ValueType::String)
            },
        ]
    }

    fn mapped(header: &[&str]) -> Vec<(usize, String, Option<String>)> {
        let header: Vec<String> = header.iter().map(|text| (*text).to_owned()).collect();
        suggest(
            &header,
            &attributes(),
            &["default".into(), "pl".into()],
            |_| RelationshipMatch::Label,
        )
        .columns
        .into_iter()
        .map(|column| (column.column, column.attribute_code, column.context_code))
        .collect()
    }

    #[test]
    fn compares_names_without_case_accents_or_punctuation() {
        assert_eq!(comparable(" Data  wydania! "), "data_wydania");
        assert_eq!(comparable("ZAŻÓŁĆ-gęślą"), "zazolc_gesla");
        assert_eq!(comparable("{{Release date}}"), "release_date");
    }

    #[test]
    fn suggests_columns_by_code_name_and_translation() {
        assert_eq!(
            mapped(&["TITLE", "Data wydania", "Marka", "Notes", "sku"]),
            [
                (0, "title".into(), None),
                (1, "release_date".into(), None),
                (2, "brand".into(), None),
                (4, "sku".into(), None),
            ]
        );
    }

    #[test]
    fn suggests_contexts_from_exported_headers_and_ignores_repeats() {
        assert_eq!(
            mapped(&[
                "title",
                "title@pl",
                "title@default",
                "title@mars",
                "sku@pl",
                "Tytuł"
            ]),
            [
                (0, "title".into(), None),
                (1, "title".into(), Some("pl".into()))
            ]
        );
    }

    #[test]
    fn relationships_get_their_default_match() {
        let header = vec!["brand".to_owned()];
        let mapping = suggest(&header, &attributes(), &[], |_| RelationshipMatch::Key);
        assert_eq!(
            mapping.columns[0].relationship_match,
            Some(RelationshipMatch::Key)
        );
    }

    #[test]
    fn checks_columns_contexts_and_update_keys() {
        let attributes = attributes();
        let contexts = vec!["default".to_owned(), "pl".to_owned()];
        let key = EnforcedUniqueKey {
            code: "sku".into(),
            attributes: vec!["sku".into()],
            scope: crate::repository::structural_constraints::UniqueKeyScope::Workspace,
            case_sensitive: false,
        };
        let column = |column, code: &str, context: Option<&str>| RecordImportColumn {
            column,
            attribute_code: code.to_owned(),
            context_code: context.map(str::to_owned),
            relationship_match: (code == "brand").then_some(RelationshipMatch::Label),
        };
        let check = |columns: Vec<RecordImportColumn>, update_key: Option<&str>| {
            check_mapping(
                &RecordImportMapping {
                    columns,
                    update_key: update_key.map(str::to_owned),
                },
                3,
                &attributes,
                &contexts,
                std::slice::from_ref(&key),
            )
        };
        assert!(
            check(
                vec![column(0, "title", None), column(1, "sku", None)],
                Some("sku")
            )
            .is_ok()
        );
        assert!(check(vec![], None).is_err());
        assert!(check(vec![column(3, "title", None)], None).is_err());
        assert!(check(vec![column(0, "title", None), column(0, "sku", None)], None).is_err());
        assert!(
            check(
                vec![column(0, "title", None), column(1, "title", None)],
                None
            )
            .is_err()
        );
        assert!(check(vec![column(0, "title", Some("mars"))], None).is_err());
        assert!(check(vec![column(0, "sku", Some("pl"))], None).is_err());
        assert!(check(vec![column(0, "photos", None)], None).is_err());
        assert!(check(vec![column(0, "title", None)], Some("sku")).is_err());
        assert!(check(vec![column(0, "title", None)], Some("missing")).is_err());
        let mut unmatched = column(0, "brand", None);
        unmatched.relationship_match = None;
        assert!(check(vec![unmatched], None).is_err());
    }
}
