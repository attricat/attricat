//! What a file can fill in a blueprint's records.

use attricat_domain::attribute_options::ContextEditable;
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::model::{Attribute, BlueprintWithAttributes};
use attricat_domain::value_type::ValueType;
use serde_json::Value;
use uuid::Uuid;

use crate::repository::record_values::ContextTree;
use crate::repository::structural_constraints::{EnforcedUniqueKey, enforced_unique_keys};
use crate::repository::{AttricatRepository, RepositoryError};

/// An attribute whose values clients write, with the names a file may give it.
#[derive(Clone, Debug)]
pub struct WritableAttribute {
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

impl WritableAttribute {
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

/// A blueprint's writable attributes, and the contexts and keys they are used with.
pub(super) struct WritableBlueprint {
    pub blueprint: BlueprintWithAttributes,
    pub attributes: Vec<WritableAttribute>,
    pub contexts: ContextTree,
    pub unique_keys: Vec<EnforcedUniqueKey>,
}

impl WritableBlueprint {
    pub(super) fn context_codes(&self) -> Vec<String> {
        self.contexts
            .nodes()
            .iter()
            .map(|node| node.code.clone())
            .collect()
    }
}

impl AttricatRepository {
    /// What a file can fill in `blueprint`'s records.
    pub(super) async fn writable_blueprint(
        &self,
        blueprint: BlueprintWithAttributes,
    ) -> Result<WritableBlueprint, RepositoryError> {
        let entries = self.list_lexicon_entries(None).await?;
        let mut connection = self.pool.acquire().await?;
        let contexts = ContextTree::load(&mut connection, self.workspace_id.0).await?;
        let unique_keys =
            enforced_unique_keys(&mut connection, self.workspace_id.0, blueprint.blueprint.id)
                .await?;
        drop(connection);
        let mut languages: Vec<&str> = entries
            .iter()
            .map(|entry| entry.language.as_str())
            .collect();
        languages.sort_unstable();
        languages.dedup();
        let attributes = blueprint
            .attributes
            .iter()
            .filter_map(|attribute| {
                let mut names = Vec::new();
                if let Some(name) = &attribute.name {
                    names.push(name.clone());
                    for language in &languages {
                        let translated = attricat_lexicon::resolve(name, |reference| {
                            entries
                                .iter()
                                .find(|entry| {
                                    entry.language == *language
                                        && entry.key == reference.key
                                        && entry.context == reference.context
                                })
                                .map(|entry| entry.text.clone())
                        });
                        if let Ok(translated) = translated {
                            names.push(translated);
                        }
                    }
                }
                WritableAttribute::from_attribute(attribute, names)
            })
            .collect();
        Ok(WritableBlueprint {
            blueprint,
            attributes,
            contexts,
            unique_keys,
        })
    }
}

/// The default context's ID, or the context `code` names.
pub(super) fn context_id(
    contexts: &ContextTree,
    code: Option<&str>,
) -> Result<Uuid, RepositoryError> {
    let code = code.unwrap_or(DEFAULT_CONTEXT_CODE);
    contexts
        .nodes()
        .iter()
        .find(|node| node.code == code)
        .map(|node| node.id)
        .ok_or(RepositoryError::InvalidContext)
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
    use serde_json::json;

    use super::*;

    #[test]
    fn choices_have_their_codes_and_labels() {
        let status = json!({
            "type": "string",
            "enum": ["draft", "released"],
            "x-attricat-status": {"version": 1, "options": [
                {"code": "draft", "label": "{{Draft}}"},
                {"code": "released"},
            ]},
        });
        assert_eq!(
            choices(Some(&status)),
            [
                ("draft".to_owned(), vec!["{{Draft}}".to_owned()]),
                ("released".to_owned(), Vec::new()),
            ]
        );
        let text =
            json!(r#"{"type":"string","enum":["s"],"x-attricat-enum-labels":{"s":"Small"}}"#);
        assert_eq!(
            choices(Some(&text)),
            [("s".to_owned(), vec!["Small".to_owned()])]
        );
        assert!(choices(None).is_empty());
    }
}
