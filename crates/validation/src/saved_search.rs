//! The Explorer search state stored by named views, share links and saved
//! searches that solution packs install. Every write path validates and
//! normalizes the state here, so equal searches are stored identically.
use crate::predicate::MAX_TAG_LENGTH;
use attricat_domain::attribute_options::Cardinality;
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::states::{DataQualityFilter, ExportStatus, RelationshipMatch};
use attricat_domain::value_type::ValueType;
use serde_json::Value;

pub const EXPLORER_SEARCH_KIND: &str = "explorer_search";
/// Longest name and description of a named saved search.
pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_STATE_BYTES: usize = 32 * 1024;
/// Most attribute filters a search, and a relationship picker, applies.
pub const MAX_FILTERS: usize = 20;
/// Most system tags a search filters by, and a saved search stores.
pub const MAX_SYSTEM_TAG_FILTERS: usize = MAX_FILTERS;
pub const MAX_SELECTED_IDS: usize = 100;
pub const MAX_BLUEPRINT_BYTES: usize = 256;
/// Longest Explorer field path, in bytes.
pub(crate) const MAX_FIELD_PATH_BYTES: usize = 512;
/// Explorer follows at most three relationship hops before the leaf field.
pub const MAX_RELATIONSHIP_HOPS: usize = 3;
/// Top-level state fields, named like the Explorer URL keys.
pub(crate) const STATE_KEYS: &[&str] = &[
    "blueprint",
    "version",
    "allVersions",
    "query",
    "context",
    "locked",
    "sort",
    "relationshipFacets",
    "attributeFilters",
    "browseBy",
    "exportStatus",
    "systemTags",
    "dataQuality",
    "outdated",
];
pub const FILTER_OPERATOR_EQ: &str = "eq";
pub const FILTER_OPERATOR_CONTAINS: &str = "contains";
pub const FILTER_OPERATOR_STARTS_WITH: &str = "starts_with";
pub const FILTER_OPERATOR_GT: &str = "gt";
pub const FILTER_OPERATOR_GTE: &str = "gte";
pub const FILTER_OPERATOR_LT: &str = "lt";
pub const FILTER_OPERATOR_LTE: &str = "lte";
pub const FILTER_OPERATOR_IS_SET: &str = "is_set";
pub const FILTER_OPERATORS: &[&str] = &[
    FILTER_OPERATOR_EQ,
    FILTER_OPERATOR_CONTAINS,
    FILTER_OPERATOR_STARTS_WITH,
    FILTER_OPERATOR_GT,
    FILTER_OPERATOR_GTE,
    FILTER_OPERATOR_LT,
    FILTER_OPERATOR_LTE,
    FILTER_OPERATOR_IS_SET,
];
/// Sorts by the revision of each record's blueprint.
pub const SORT_BLUEPRINT_VERSION: &str = "blueprint_version";
/// Sorts by publication status in a publication channel's context.
pub const SORT_PUBLICATION_STATUS: &str = "publication_status";
/// Explorer sort fields that are not attribute paths.
pub const SYSTEM_SORT_FIELDS: &[&str] = &[SORT_BLUEPRINT_VERSION, SORT_PUBLICATION_STATUS];
/// Sorts records that carry the system tag after this prefix apart from the
/// rest, for example `system_tag:attricat.needs_attention`.
pub const SYSTEM_TAG_SORT_PREFIX: &str = "system_tag:";

/// The tag a `system_tag:` sort field orders by, when it names one.
pub fn system_tag_sort(field: &str) -> Option<&str> {
    field
        .strip_prefix(SYSTEM_TAG_SORT_PREFIX)
        .filter(|tag| !tag.trim().is_empty() && tag.len() <= MAX_TAG_LENGTH)
}

/// Whether `field` sorts by record state rather than an attribute path.
pub fn is_system_sort_field(field: &str) -> bool {
    SYSTEM_SORT_FIELDS.contains(&field) || field.starts_with(SYSTEM_TAG_SORT_PREFIX)
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

fn valid_attribute_filter(filter: &Value) -> bool {
    filter.as_object().is_some_and(|filter| {
        filter
            .keys()
            .all(|key| matches!(key.as_str(), "field" | "operator" | "value"))
            && non_empty_str(filter.get("field")).is_some()
            && filter
                .get("operator")
                .and_then(Value::as_str)
                .zip(filter.get("value"))
                .is_some_and(|(operator, value)| filter_condition_shape_valid(operator, value))
    })
}

/// Unique, non-empty system tags that every result must carry.
fn valid_system_tags(tags: &Value) -> bool {
    tags.as_array().is_some_and(|tags| {
        tags.len() <= MAX_SYSTEM_TAG_FILTERS
            && tags.iter().all(|tag| {
                tag.as_str()
                    .is_some_and(|tag| !tag.trim().is_empty() && tag.len() <= MAX_TAG_LENGTH)
            })
            && tags.iter().collect::<std::collections::HashSet<_>>().len() == tags.len()
    })
}

/// `{extension, connection?, status}`: records with that export status at
/// one destination.
fn valid_export_status(filter: &Value) -> bool {
    filter.as_object().is_some_and(|filter| {
        filter
            .keys()
            .all(|key| matches!(key.as_str(), "extension" | "connection" | "status"))
            && non_empty_str(filter.get("extension")).is_some_and(|id| id.len() <= 128)
            && filter.get("connection").is_none_or(|connection| {
                connection
                    .as_str()
                    .is_some_and(crate::is_valid_connection_key)
            })
            && filter
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| ExportStatus::parse(status).is_some())
    })
}

fn valid_relationship_facet(facet: &Value) -> bool {
    facet.as_object().is_some_and(|facet| {
        facet
            .keys()
            .all(|key| {
                matches!(
                    key.as_str(),
                    "field"
                        | "selectedIds"
                        | "targetBlueprint"
                        | "hierarchyField"
                        | "ownTree"
                        | "match"
                )
            })
            && non_empty_str(facet.get("field")).is_some()
            && facet.get("selectedIds").is_none_or(|ids| {
                ids.as_array().is_some_and(|ids| {
                    ids.len() <= MAX_SELECTED_IDS
                        && ids.iter().all(|id| {
                            id.as_str()
                                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                        })
                })
            })
            && facet.get("targetBlueprint").is_none_or(Value::is_string)
            // A browse rail tree: the target's hierarchy field, or the
            // searched blueprint's own tree.
            && facet
                .get("hierarchyField")
                .is_none_or(|field| non_empty_str(Some(field)).is_some())
            && facet
                .get("ownTree")
                .is_none_or(|own_tree| own_tree == &Value::Bool(true))
            // How several selected records match; absent means `any`.
            && facet.get("match").is_none_or(|mode| {
                mode.as_str()
                    .and_then(RelationshipMatch::parse)
                    .is_some()
            })
    })
}

/// The browse rail's field: `false` when hidden, or a relationship path of
/// at most [`MAX_RELATIONSHIP_HOPS`] hops.
fn valid_browse_by(browse_by: &Value) -> bool {
    match browse_by {
        Value::Bool(hidden) => !hidden,
        Value::String(path) => {
            field_path(path).is_ok_and(|segments| segments.len() <= MAX_RELATIONSHIP_HOPS)
        }
        _ => false,
    }
}

/// Validates the shape of an Explorer search state. It does not resolve
/// blueprint, context or attribute references.
pub fn validate_state(kind: &str, state: &Value) -> Result<(), String> {
    if kind != EXPLORER_SEARCH_KIND {
        return Err("unsupported saved view kind".into());
    }
    let bytes = serde_json::to_vec(state).map_err(|_| "invalid state".to_owned())?;
    if bytes.len() > MAX_STATE_BYTES {
        return Err("search state exceeds 32 KiB".into());
    }
    let object = state
        .as_object()
        .ok_or_else(|| "search state must be an object".to_owned())?;
    if object.keys().any(|key| !STATE_KEYS.contains(&key.as_str()))
        || !object
            .get("blueprint")
            .and_then(Value::as_str)
            .is_some_and(|code| !code.trim().is_empty() && code.len() <= MAX_BLUEPRINT_BYTES)
    {
        return Err("invalid Explorer search state".into());
    }
    if let Some(filters) = object.get("attributeFilters") {
        let filters = filters
            .as_array()
            .ok_or_else(|| "attributeFilters must be an array".to_owned())?;
        if filters.len() > MAX_FILTERS || !filters.iter().all(valid_attribute_filter) {
            return Err("invalid attributeFilters".into());
        }
    }
    if let Some(facets) = object.get("relationshipFacets") {
        let facets = facets
            .as_array()
            .ok_or_else(|| "relationshipFacets must be an array".to_owned())?;
        if facets.len() > MAX_FILTERS || !facets.iter().all(valid_relationship_facet) {
            return Err("invalid relationshipFacets".into());
        }
    }
    let invalid_sort = object.get("sort").is_some_and(|sort| {
        sort.as_object().is_none_or(|sort| {
            sort.len() != 2
                || non_empty_str(sort.get("field")).is_none()
                || !matches!(
                    sort.get("direction").and_then(Value::as_str),
                    Some("asc" | "desc")
                )
        })
    });
    if invalid_sort
        || object
            .get("browseBy")
            .is_some_and(|value| !valid_browse_by(value))
        || object
            .get("exportStatus")
            .is_some_and(|value| !valid_export_status(value))
        || object.get("dataQuality").is_some_and(|value| {
            value
                .as_str()
                .is_none_or(|filter| DataQualityFilter::parse(filter).is_none())
        })
        || object
            .get("systemTags")
            .is_some_and(|value| !valid_system_tags(value))
        || object
            .get("version")
            .is_some_and(|version| version.as_u64().is_none_or(|version| version == 0))
        || ["allVersions", "locked", "outdated"]
            .iter()
            .any(|key| object.get(*key).is_some_and(|value| !value.is_boolean()))
        || ["query", "context"].iter().any(|key| {
            object
                .get(*key)
                .is_some_and(|value| value.as_str().is_none_or(str::is_empty))
        })
    {
        return Err("invalid Explorer search state".into());
    }
    Ok(())
}

/// Normalizes a validated state: trims codes and the query, and drops
/// defaults (false flags, empty lists, the default context, a blank context or
/// query).
pub fn normalize_state(state: &Value) -> Value {
    let mut state = state.clone();
    let Some(object) = state.as_object_mut() else {
        return state;
    };
    for key in ["blueprint", "query", "context"] {
        if let Some(Value::String(value)) = object.get_mut(key) {
            *value = value.trim().to_owned();
        }
    }
    for key in ["allVersions", "locked", "outdated"] {
        if object.get(key) == Some(&Value::Bool(false)) {
            object.remove(key);
        }
    }
    for key in ["attributeFilters", "relationshipFacets", "systemTags"] {
        if object
            .get(key)
            .is_some_and(|value| value.as_array().is_some_and(Vec::is_empty))
        {
            object.remove(key);
        }
    }
    if object.get("context").and_then(Value::as_str) == Some(DEFAULT_CONTEXT_CODE) {
        object.remove("context");
    }
    for key in ["query", "context"] {
        if object.get(key).and_then(Value::as_str) == Some("") {
            object.remove(key);
        }
    }
    state
}

/// The target blueprint a browse hop is checked against: the relationship's
/// single target or, for a path of one hop, the first of several targets,
/// whose records the rail then lists together. A hop that another follows
/// needs a single target to continue in.
fn browse_hop_target<'a>(
    target_blueprint: Option<&'a str>,
    target_blueprints: &'a [String],
    hops: usize,
) -> Option<&'a str> {
    target_blueprint.or_else(|| {
        target_blueprints
            .first()
            .filter(|_| hops == 1)
            .map(String::as_str)
    })
}

/// Whether one hop of a relationship path of `hops` hops can be browsed: a
/// relationship with one target blueprint and, on a path of several hops, a
/// single value (`cardinality: one`), as for sortable table paths. Each
/// source then reaches at most one node of the browsed blueprint.
pub fn browse_path_hop(
    value_type: ValueType,
    target_blueprint: Option<&str>,
    cardinality: Option<Cardinality>,
    hops: usize,
) -> bool {
    value_type == ValueType::Relationship
        && target_blueprint.is_some()
        && (hops == 1 || cardinality == Some(Cardinality::One))
}

/// Whether a relationship declared with `target_blueprint` and
/// `target_blueprints` can be hop `hops` of a browse path: as
/// [`browse_path_hop`] against its [`browse_hop_target`].
pub fn browse_hop(
    value_type: ValueType,
    target_blueprint: Option<&str>,
    target_blueprints: &[String],
    cardinality: Option<Cardinality>,
    hops: usize,
) -> bool {
    browse_path_hop(
        value_type,
        browse_hop_target(target_blueprint, target_blueprints, hops),
        cardinality,
        hops,
    )
}

/// Separates the relationship hops and the leaf of a field path, such as
/// `spec.grade.code`.
pub const FIELD_PATH_SEPARATOR: &str = ".";

/// Splits an Explorer field path into relationship hops and the leaf, and
/// checks the hop limit. Every segment must be a valid code.
pub fn field_path(path: &str) -> Result<Vec<&str>, String> {
    let segments = path.split(FIELD_PATH_SEPARATOR).collect::<Vec<_>>();
    if path.len() > MAX_FIELD_PATH_BYTES
        || !segments.iter().all(|segment| crate::is_valid_code(segment))
    {
        return Err(format!("field '{path}' is not a valid attribute path"));
    }
    if segments.len() > MAX_RELATIONSHIP_HOPS + 1 {
        return Err(format!(
            "field '{path}' follows more than {MAX_RELATIONSHIP_HOPS} relationship hops"
        ));
    }
    Ok(segments)
}

/// Why a filter condition does not suit the attribute it names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterConditionError {
    /// The operator does not apply to the attribute's value type.
    Operator,
    /// The value is not one of the attribute's value type.
    Value,
}

/// Checks a `{field, operator, value}` condition on an attribute of
/// `value_type`, as record search and relationship pickers apply it, and
/// returns the value as the text a search compares. `is_set` takes a boolean;
/// strings compare with `eq`, `contains` and `starts_with`; numbers, dates
/// and times also order; booleans compare with `eq`; a file only has
/// `is_set`.
pub fn filter_condition_value(
    value_type: ValueType,
    operator: &str,
    value: &Value,
) -> Result<String, FilterConditionError> {
    let presence = operator == FILTER_OPERATOR_IS_SET;
    let valid_operator = match value_type {
        ValueType::String => {
            presence
                || matches!(
                    operator,
                    FILTER_OPERATOR_EQ | FILTER_OPERATOR_CONTAINS | FILTER_OPERATOR_STARTS_WITH
                )
        }
        ValueType::Number
        | ValueType::Integer
        | ValueType::Date
        | ValueType::Datetime
        | ValueType::Time => {
            presence
                || matches!(
                    operator,
                    FILTER_OPERATOR_EQ
                        | FILTER_OPERATOR_GT
                        | FILTER_OPERATOR_GTE
                        | FILTER_OPERATOR_LT
                        | FILTER_OPERATOR_LTE
                )
        }
        ValueType::Boolean => presence || operator == FILTER_OPERATOR_EQ,
        // A file value has no comparable scalar, only attached files.
        ValueType::File => presence,
        _ => false,
    };
    if !valid_operator {
        return Err(FilterConditionError::Operator);
    }
    if presence {
        return value
            .as_bool()
            .map(|value| value.to_string())
            .ok_or(FilterConditionError::Value);
    }
    match value_type {
        ValueType::String => value.as_str().map(str::to_owned),
        ValueType::Number => value.as_number().map(ToString::to_string),
        ValueType::Integer => value.as_i64().map(|value| value.to_string()),
        ValueType::Boolean => value.as_bool().map(|value| value.to_string()),
        ValueType::Date => value.as_str().and_then(|value| {
            chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .map(|_| value.to_owned())
        }),
        ValueType::Datetime => value.as_str().and_then(|value| {
            chrono::DateTime::parse_from_rfc3339(value)
                .ok()
                .map(|_| value.to_owned())
        }),
        ValueType::Time => value.as_str().and_then(|value| {
            ["%H:%M", "%H:%M:%S", "%H:%M:%S%.f"]
                .iter()
                .any(|format| chrono::NaiveTime::parse_from_str(value, format).is_ok())
                .then(|| value.to_owned())
        }),
        _ => None,
    }
    .ok_or(FilterConditionError::Value)
}

/// Whether a `{field, operator, value}` condition is well formed, before its
/// field is resolved: a known operator and a scalar value (a boolean for
/// `is_set`).
pub fn filter_condition_shape_valid(operator: &str, value: &Value) -> bool {
    FILTER_OPERATORS.contains(&operator)
        && if operator == FILTER_OPERATOR_IS_SET {
            value.is_boolean()
        } else {
            value.is_string() || value.is_number() || value.is_boolean()
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn export_status_filters_are_saved_and_checked() {
        let filtered = |filter| json!({"blueprint": "product", "exportStatus": filter});
        validate_state(
            EXPLORER_SEARCH_KIND,
            &filtered(
                json!({"extension": "acme.shop", "connection": "shop-eu", "status": "rejected"}),
            ),
        )
        .unwrap();
        validate_state(
            EXPLORER_SEARCH_KIND,
            &filtered(json!({"extension": "acme.shop", "status": "synced"})),
        )
        .unwrap();
        for invalid in [
            json!({"extension": "acme.shop", "status": "lost"}),
            json!({"extension": "", "status": "synced"}),
            json!({"extension": "acme.shop", "connection": "a b", "status": "synced"}),
            json!({"extension": "acme.shop", "status": "synced", "extra": 1}),
        ] {
            assert!(validate_state(EXPLORER_SEARCH_KIND, &filtered(invalid)).is_err());
        }
    }

    #[test]
    fn system_tag_filters_are_saved_and_checked() {
        let tagged = |tags| json!({"blueprint": "product", "systemTags": tags});
        let state = tagged(json!(["needs-review", "acme.shop:pending"]));
        validate_state(EXPLORER_SEARCH_KIND, &state).unwrap();
        assert_eq!(normalize_state(&state), state);
        assert_eq!(
            normalize_state(&tagged(json!([]))),
            json!({"blueprint": "product"})
        );
        for invalid in [
            json!("needs-review"),
            json!([""]),
            json!(["  "]),
            json!(["a", "a"]),
            json!([1]),
            json!(["x".repeat(MAX_TAG_LENGTH + 1)]),
            json!((0..=MAX_FILTERS).map(|n| n.to_string()).collect::<Vec<_>>()),
        ] {
            assert!(validate_state(EXPLORER_SEARCH_KIND, &tagged(invalid)).is_err());
        }
    }

    #[test]
    fn data_quality_filters_are_saved_and_checked() {
        let filtered = |filter| json!({"blueprint": "product", "dataQuality": filter});
        for filter in DataQualityFilter::codes() {
            validate_state(EXPLORER_SEARCH_KIND, &filtered(json!(filter))).unwrap();
        }
        for invalid in [json!("broken"), json!(true), json!(["open"])] {
            assert!(validate_state(EXPLORER_SEARCH_KIND, &filtered(invalid)).is_err());
        }
    }

    #[test]
    fn outdated_flag_is_saved_and_checked() {
        let flagged =
            |value| json!({"blueprint": "product", "allVersions": true, "outdated": value});
        validate_state(EXPLORER_SEARCH_KIND, &flagged(json!(true))).unwrap();
        assert_eq!(
            normalize_state(&flagged(json!(false))),
            json!({"blueprint": "product", "allVersions": true})
        );
        for invalid in [json!("yes"), json!(1)] {
            assert!(validate_state(EXPLORER_SEARCH_KIND, &flagged(invalid)).is_err());
        }
    }

    #[test]
    fn validates_and_normalizes_like_every_writer() {
        let state = json!({"blueprint":" product ","query":"   ","locked":false,"context":"default","attributeFilters":[]});
        validate_state(EXPLORER_SEARCH_KIND, &state).unwrap();
        assert_eq!(normalize_state(&state), json!({"blueprint":"product"}));
        // A blank context would be stored as an empty one, which is invalid.
        let blank_context = json!({"blueprint":"product","context":"  "});
        validate_state(EXPLORER_SEARCH_KIND, &blank_context).unwrap();
        assert_eq!(
            normalize_state(&blank_context),
            json!({"blueprint":"product"})
        );
        assert!(validate_state("dashboard", &state).is_err());
        assert!(validate_state(EXPLORER_SEARCH_KIND, &json!({"blueprint":"p","extra":1})).is_err());
        assert!(
            validate_state(EXPLORER_SEARCH_KIND, &json!({"blueprint":"p","query":""})).is_err()
        );
        assert!(
            validate_state(
                EXPLORER_SEARCH_KIND,
                &json!({"blueprint":"p","sort":{"field":"a","direction":"up"}})
            )
            .is_err()
        );
    }

    #[test]
    fn presence_filters_require_boolean_values_and_preserve_false() {
        for value in [json!(true), json!(false)] {
            let state = json!({"blueprint":"task","attributeFilters":[{
                "field":"assignee","operator":"is_set","value":value
            }]});
            validate_state(EXPLORER_SEARCH_KIND, &state).unwrap();
            assert_eq!(normalize_state(&state), state);
        }
        for value in [json!("false"), json!(0), Value::Null, json!([])] {
            assert!(
                validate_state(
                    EXPLORER_SEARCH_KIND,
                    &json!({
                        "blueprint":"task","attributeFilters":[{
                            "field":"assignee","operator":"is_set","value":value
                        }]
                    })
                )
                .is_err()
            );
        }
    }

    #[test]
    fn browse_rail_state_round_trips() {
        let id = uuid::Uuid::new_v4();
        for browse_by in [json!("model.brand"), json!("category"), json!(false)] {
            let state = json!({
                "blueprint": "vehicle",
                "browseBy": browse_by,
                "relationshipFacets": [
                    {"field": "model.body_type", "selectedIds": [id], "targetBlueprint": "body_type", "hierarchyField": "parent"},
                    {"field": "parent", "selectedIds": [id], "hierarchyField": "parent", "ownTree": true},
                ],
            });
            validate_state(EXPLORER_SEARCH_KIND, &state).unwrap();
            assert_eq!(normalize_state(&state), state);
        }
        for browse_by in [
            json!(true),
            json!(""),
            json!("a.b.c.d"),
            json!("a..b"),
            json!(1),
        ] {
            assert!(
                validate_state(
                    EXPLORER_SEARCH_KIND,
                    &json!({"blueprint": "vehicle", "browseBy": browse_by})
                )
                .is_err()
            );
        }
        let all = json!({
            "blueprint": "order",
            "relationshipFacets": [
                {"field": "order_line.item", "selectedIds": [id, uuid::Uuid::new_v4()], "targetBlueprint": "item", "match": "all"},
            ],
        });
        validate_state(EXPLORER_SEARCH_KIND, &all).unwrap();
        assert_eq!(normalize_state(&all), all);
        for facet in [
            json!({"field": "model.brand", "hierarchyField": ""}),
            json!({"field": "parent", "ownTree": false}),
            json!({"field": "order_line.item", "match": "every"}),
            json!({"field": "order_line.item", "match": true}),
        ] {
            assert!(
                validate_state(
                    EXPLORER_SEARCH_KIND,
                    &json!({"blueprint": "vehicle", "relationshipFacets": [facet]})
                )
                .is_err()
            );
        }
    }

    #[test]
    fn field_paths_follow_at_most_three_hops() {
        assert_eq!(field_path("a.b.c.d").unwrap().len(), 4);
        assert!(field_path("a.b.c.d.e").is_err());
        assert!(field_path("a..b").is_err());
    }
}
