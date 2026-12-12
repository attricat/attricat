use std::collections::HashSet;

use attricat_domain::value_type::ValueType;
use attricat_validation::saved_search::{MAX_RELATIONSHIP_HOPS, browse_hop};

use crate::ast::{DROPDOWN_OPTION_VIEW, EXPLORER_VIEW, IncomingDisplay, PAGE_TITLE_VIEW};
use crate::{
    BlueprintError, BlueprintKind, BrowseBy, ComponentReference, DETAIL_VIEW, EditorReference,
    EffectiveAttribute, LINKED_CREATE_VIEW, LinkedCreateAction, MAX_GRID_COLUMNS,
    MAX_LINKED_CREATE_ACTIONS, MAX_SUFFIX_PATHS, MAX_VIEW_EXTENSIONS, QUICK_CREATE_VIEW,
    TABLE_VIEW, TableColumn, ViewDefinition, ViewNode, component_manifest::validate_component,
    parser::validate_code, view_extension_key,
};

pub(crate) fn validate_view(
    view: &str,
    definition: &ViewDefinition,
    attributes: &[EffectiveAttribute],
    blueprint_code: &str,
    blueprint_kind: &BlueprintKind,
) -> Result<(), BlueprintError> {
    validate_view_extensions(view, definition, blueprint_kind)?;
    validate_record_tabs(view, definition)?;
    match definition {
        ViewDefinition::DropdownOption { fields, .. } => {
            if fields.is_empty() {
                return Err(BlueprintError::EmptyDropdownOptionFields);
            }
            let mut unique_fields = HashSet::new();
            for field in fields {
                if field.trim().is_empty() || !unique_fields.insert(field) {
                    return Err(BlueprintError::DuplicateDropdownOptionField(field.clone()));
                }
                if field.contains(LABEL_PATH_SEPARATOR) {
                    validate_label_path(field, attributes)?;
                } else {
                    validate_view_field(view, field, attributes, false)?;
                }
            }
        }
        ViewDefinition::PageTitle { fields, .. } => {
            if view != PAGE_TITLE_VIEW || *blueprint_kind != BlueprintKind::Record {
                return Err(BlueprintError::InvalidPageTitleView);
            }
            if fields.is_empty() {
                return Err(BlueprintError::EmptyPageTitleFields);
            }
            let mut unique_fields = HashSet::new();
            for field in fields {
                if field.trim().is_empty() || !unique_fields.insert(field) {
                    return Err(BlueprintError::DuplicatePageTitleField(field.clone()));
                }
                validate_view_field(view, field, attributes, false)?;
            }
        }
        ViewDefinition::QuickCreate { fields } => {
            validate_quick_create(view, fields, attributes, blueprint_kind)?;
        }
        ViewDefinition::LinkedCreate { actions } => {
            validate_linked_create(view, actions, blueprint_kind)?;
        }
        ViewDefinition::Table {
            columns,
            component,
            extensions,
        } => {
            // A table that only places extensions keeps the default columns.
            if columns.is_none() && extensions.is_empty() {
                return Err(BlueprintError::EmptyTableColumns);
            }
            // Validate the table component's identity, placement and
            // capability before resolving column paths.
            validate_component(component.as_ref(), view, "table", None)?;
            if let Some(columns) = columns {
                validate_table_columns(columns, attributes, component.as_ref())?;
            }
        }
        ViewDefinition::Explorer { browse_by, .. } => {
            if view != EXPLORER_VIEW || *blueprint_kind != BlueprintKind::Record {
                return Err(BlueprintError::InvalidExplorerView);
            }
            match browse_by {
                None | Some(BrowseBy::Hidden(false)) => {}
                Some(BrowseBy::Hidden(true)) => {
                    return Err(BlueprintError::InvalidBrowseByField("true".to_owned()));
                }
                Some(BrowseBy::Field(path)) => validate_browse_by_path(path, attributes)?,
            }
        }
        ViewDefinition::Stack {
            children,
            component,
            ..
        } => {
            validate_stack_component(component.as_ref(), view, children, attributes)?;
            validate_view_nodes(view, children, attributes, blueprint_code)?;
        }
        ViewDefinition::Grid {
            children,
            columns,
            component,
            ..
        } => {
            validate_grid_columns(view, *columns)?;
            validate_non_data_component(component.as_ref())?;
            validate_view_nodes(view, children, attributes, blueprint_code)?;
        }
        ViewDefinition::Section {
            children,
            component,
            ..
        } => {
            validate_non_data_component(component.as_ref())?;
            validate_view_nodes(view, children, attributes, blueprint_code)?;
        }
        ViewDefinition::Tabs {
            tabs, component, ..
        } => {
            validate_non_data_component(component.as_ref())?;
            for tab in tabs {
                validate_view_nodes(view, &tab.children, attributes, blueprint_code)?;
            }
        }
        ViewDefinition::Accordion {
            sections,
            component,
            ..
        } => {
            validate_non_data_component(component.as_ref())?;
            for section in sections {
                validate_view_nodes(view, &section.children, attributes, blueprint_code)?;
            }
        }
    }
    Ok(())
}

/// `views.quick_create` lists distinct attributes of the record blueprint
/// that people set in a form: scalar, file or relationship attributes, not
/// relationship paths, nor readonly (including movement-managed), generated,
/// balance or `owned_records` attributes.
fn validate_quick_create(
    view: &str,
    fields: &[String],
    attributes: &[EffectiveAttribute],
    blueprint_kind: &BlueprintKind,
) -> Result<(), BlueprintError> {
    if view != QUICK_CREATE_VIEW || *blueprint_kind != BlueprintKind::Record {
        return Err(BlueprintError::InvalidQuickCreateView);
    }
    if fields.is_empty() {
        return Err(BlueprintError::EmptyQuickCreateFields);
    }
    let mut unique_fields = HashSet::new();
    for field in fields {
        if field.trim().is_empty() || !unique_fields.insert(field) {
            return Err(BlueprintError::DuplicateQuickCreateField(field.clone()));
        }
        let attribute = attributes
            .iter()
            .find(|attribute| attribute.code == *field)
            .ok_or_else(|| BlueprintError::UnknownViewField {
                view: view.to_owned(),
                field: field.clone(),
            })?;
        if attribute.readonly
            || attribute.generated.is_some()
            || attribute.balance.is_some()
            || attribute.value_type == ValueType::OwnedRecords
        {
            return Err(BlueprintError::NonWritableQuickCreateField(field.clone()));
        }
    }
    Ok(())
}

/// `views.linked_create` declares one to [`MAX_LINKED_CREATE_ACTIONS`]
/// distinct actions. Whether each source blueprint has the relationship and
/// it targets this blueprint is checked across blueprints, like an
/// `incoming_relationship_list` selector.
fn validate_linked_create(
    view: &str,
    actions: &[LinkedCreateAction],
    blueprint_kind: &BlueprintKind,
) -> Result<(), BlueprintError> {
    if view != LINKED_CREATE_VIEW || *blueprint_kind != BlueprintKind::Record {
        return Err(BlueprintError::InvalidLinkedCreateView);
    }
    if actions.is_empty() {
        return Err(BlueprintError::EmptyLinkedCreateActions);
    }
    if actions.len() > MAX_LINKED_CREATE_ACTIONS {
        return Err(BlueprintError::TooManyLinkedCreateActions {
            max: MAX_LINKED_CREATE_ACTIONS,
        });
    }
    let mut unique_actions = HashSet::new();
    for action in actions {
        validate_code(&action.source_blueprint, "source_blueprint")?;
        validate_code(&action.field, "field")?;
        if !unique_actions.insert((&action.source_blueprint, &action.field)) {
            return Err(BlueprintError::DuplicateLinkedCreateAction {
                source_blueprint: action.source_blueprint.clone(),
                field: action.field.clone(),
            });
        }
    }
    Ok(())
}

/// A record blueprint's `detail` layout and `table` may list the extension
/// contributions placed in them: at most [`MAX_VIEW_EXTENSIONS`] distinct
/// `<extension-id>/<contribution-id>` entries. Whether each names an enabled
/// contribution is checked when the blueprint is saved, and only warned
/// about, so a blueprint may list an extension installed later.
fn validate_view_extensions(
    view: &str,
    definition: &ViewDefinition,
    blueprint_kind: &BlueprintKind,
) -> Result<(), BlueprintError> {
    let extensions = definition.extensions();
    if extensions.is_empty() {
        return Ok(());
    }
    let invalid = |message: String| Err(BlueprintError::InvalidViewExtensions(message));
    let placed = match view {
        TABLE_VIEW => matches!(definition, ViewDefinition::Table { .. }),
        DETAIL_VIEW => !matches!(definition, ViewDefinition::Table { .. }),
        _ => false,
    };
    if !placed || *blueprint_kind != BlueprintKind::Record {
        return invalid(format!(
            "only a record blueprint's views.detail and views.table can list extensions, not views.{view}"
        ));
    }
    if extensions.len() > MAX_VIEW_EXTENSIONS {
        return invalid(format!(
            "views.{view} lists more than {MAX_VIEW_EXTENSIONS} extensions"
        ));
    }
    let mut seen = HashSet::new();
    for entry in extensions {
        if view_extension_key(entry).is_none() {
            return invalid(format!(
                "views.{view} entry '{entry}' must be <extension-id>/<contribution-id>"
            ));
        }
        if !seen.insert(entry.as_str()) {
            return invalid(format!("views.{view} lists '{entry}' more than once"));
        }
    }
    Ok(())
}

/// `record_tabs` arranges the record page's extension tabs, so only
/// `views.detail` sets it; its `default` is one of the view's `extensions`.
fn validate_record_tabs(view: &str, definition: &ViewDefinition) -> Result<(), BlueprintError> {
    let Some(record_tabs) = definition.record_tabs() else {
        return Ok(());
    };
    let invalid = |message: String| Err(BlueprintError::InvalidViewExtensions(message));
    // A detail view that lists extensions was checked to be a record's.
    if view != DETAIL_VIEW || definition.extensions().is_empty() {
        return invalid(format!(
            "only views.detail can set record_tabs, for the tabs its extensions list, not views.{view}"
        ));
    }
    match &record_tabs.default {
        Some(default) if !definition.extensions().contains(default) => invalid(format!(
            "views.detail record_tabs.default '{default}' must be one of its extensions"
        )),
        None if !record_tabs.data.is_shown() => invalid(
            "views.detail record_tabs.data: hidden needs a record_tabs.default tab".to_owned(),
        ),
        _ => Ok(()),
    }
}

fn validate_view_nodes(
    view: &str,
    nodes: &[ViewNode],
    attributes: &[EffectiveAttribute],
    blueprint_code: &str,
) -> Result<(), BlueprintError> {
    for node in nodes {
        match node {
            ViewNode::Stack {
                children,
                component,
            } => {
                validate_stack_component(component.as_ref(), view, children, attributes)?;
                validate_view_nodes(view, children, attributes, blueprint_code)?;
            }
            ViewNode::Grid {
                children,
                columns,
                component,
            } => {
                validate_grid_columns(view, *columns)?;
                validate_non_data_component(component.as_ref())?;
                validate_view_nodes(view, children, attributes, blueprint_code)?;
            }
            ViewNode::Section {
                children,
                component,
            } => {
                validate_non_data_component(component.as_ref())?;
                validate_view_nodes(view, children, attributes, blueprint_code)?;
            }
            ViewNode::Tabs { tabs, component } => {
                validate_non_data_component(component.as_ref())?;
                for tab in tabs {
                    validate_view_nodes(view, &tab.children, attributes, blueprint_code)?;
                }
            }
            ViewNode::Accordion {
                sections,
                component,
            } => {
                validate_non_data_component(component.as_ref())?;
                for section in sections {
                    validate_view_nodes(view, &section.children, attributes, blueprint_code)?;
                }
            }
            ViewNode::Heading { component, .. }
            | ViewNode::Text { component, .. }
            | ViewNode::Divider { component } => validate_non_data_component(component.as_ref())?,
            ViewNode::Field { .. }
            | ViewNode::RelationshipList { .. }
            | ViewNode::IncomingRelationshipList { .. } => {}
        }
        match node {
            ViewNode::Field {
                field,
                component,
                editor,
                suffix,
            } => {
                let attribute = validate_view_field(view, field, attributes, false)?;
                validate_suffix(
                    view,
                    field,
                    suffix.as_deref(),
                    Some(attribute.value_type),
                    attributes,
                )?;
                validate_component(
                    component.as_ref(),
                    view,
                    "field",
                    Some(attribute.value_type),
                )?;
                if let Some(editor) = editor {
                    if attribute.value_type == ValueType::OwnedRecords {
                        return Err(BlueprintError::OwnedRecordsOutsideDetail {
                            view: view.to_owned(),
                            field: field.clone(),
                        });
                    }
                    validate_field_editor(view, field, editor)?;
                }
            }
            ViewNode::RelationshipList { field, component } => {
                let attribute = validate_view_field(view, field, attributes, true)?;
                validate_component(
                    component.as_ref(),
                    view,
                    "relationship_list",
                    Some(attribute.value_type),
                )?;
                if component.as_ref().is_some_and(|component| {
                    component.id == "attricat.relationship_hierarchy"
                        && component
                            .props
                            .get("parent_field")
                            .and_then(serde_json::Value::as_str)
                            .is_none_or(|parent_field| parent_field.trim().is_empty())
                }) && attribute.target_blueprint.as_deref() != Some(blueprint_code)
                {
                    return Err(BlueprintError::HierarchyFieldMustTargetOwnBlueprint {
                        view: view.to_owned(),
                        field: field.clone(),
                    });
                }
            }
            ViewNode::IncomingRelationshipList {
                label,
                relationships,
                page_size,
                display,
                editable,
                columns,
                create,
                component,
            } => {
                if view != DETAIL_VIEW {
                    return Err(BlueprintError::IncomingRelationshipListOutsideDetail);
                }
                if label.trim().is_empty() {
                    return Err(BlueprintError::EmptyIncomingRelationshipLabel {
                        view: view.to_owned(),
                    });
                }
                if relationships.is_empty() {
                    return Err(BlueprintError::EmptyIncomingRelationships {
                        view: view.to_owned(),
                    });
                }
                if *page_size == 0 {
                    return Err(BlueprintError::InvalidIncomingRelationshipPageSize {
                        view: view.to_owned(),
                    });
                }
                for relationship in relationships {
                    validate_code(&relationship.source_blueprint, "source_blueprint")?;
                    validate_code(&relationship.field, "field")?;
                }
                if *display == IncomingDisplay::Table && relationships.len() != 1 {
                    return Err(BlueprintError::InvalidIncomingRelationshipTable {
                        view: view.to_owned(),
                        message: "display: table lists exactly one relationship".to_owned(),
                    });
                }
                if (*editable || !columns.is_empty()) && *display != IncomingDisplay::Table {
                    return Err(BlueprintError::InvalidIncomingRelationshipTable {
                        view: view.to_owned(),
                        message: "editable and columns need display: table".to_owned(),
                    });
                }
                if (!*create
                    || relationships
                        .iter()
                        .any(|relationship| !relationship.create))
                    && *display == IncomingDisplay::Table
                {
                    return Err(BlueprintError::InvalidIncomingRelationshipTable {
                        view: view.to_owned(),
                        message: "create needs display: links".to_owned(),
                    });
                }
                for column in columns {
                    validate_code(column, "column")?;
                }
                validate_component(component.as_ref(), view, "incoming_relationship_list", None)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// An editor is an enabled extension's contribution, resolved while saving and
/// publishing; the compiler rejects only malformed references.
fn validate_field_editor(
    view: &str,
    field: &str,
    editor: &EditorReference,
) -> Result<(), BlueprintError> {
    if view != DETAIL_VIEW {
        return Err(BlueprintError::FieldEditorOutsideDetail {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    if !is_contribution_id(&editor.extension_id)
        || !is_contribution_id(&editor.id)
        || editor.version == 0
        || (!editor.props.is_null() && !editor.props.is_object())
    {
        return Err(BlueprintError::InvalidFieldEditor {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    Ok(())
}

/// Whether `id` is written like an extension or contribution identifier:
/// ASCII letters, digits, `.`, `_` and `-`.
fn is_contribution_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn validate_table_columns(
    columns: &[TableColumn],
    attributes: &[EffectiveAttribute],
    table_component: Option<&ComponentReference>,
) -> Result<(), BlueprintError> {
    if columns.is_empty() {
        return Err(BlueprintError::EmptyTableColumns);
    }
    let mut seen = HashSet::new();
    for column in columns {
        if !seen.insert(&column.field) {
            return Err(BlueprintError::DuplicateTableColumn {
                field: column.field.clone(),
            });
        }
        if column
            .label
            .as_ref()
            .is_some_and(|label| label.trim().is_empty())
        {
            return Err(BlueprintError::InvalidTableColumnPath {
                field: column.field.clone(),
            });
        }
        if let Some(renderer) = &column.renderer {
            if !renderer.props.is_null() && !renderer.props.is_object() {
                return Err(BlueprintError::InvalidTableColumnRendererProps);
            }
            // Extension renderers are resolved while saving/publishing. The
            // compiler can still reject malformed references without knowing
            // the workspace's installed extensions.
            if !is_contribution_id(&renderer.id) || renderer.version == 0 {
                return Err(BlueprintError::InvalidTableColumnPath {
                    field: column.field.clone(),
                });
            }
        }
        let parts: Vec<_> = column.field.split('.').collect();
        if parts.len() > MAX_RELATIONSHIP_HOPS + 1 {
            return Err(BlueprintError::InvalidTableColumnPath {
                field: column.field.clone(),
            });
        }
        for part in &parts {
            validate_code(part, "table column path segment")?;
        }
        // A linked cell is drawn by the table, so a renderer would hide it.
        if column.link && column.renderer.is_some() {
            return Err(BlueprintError::TableColumnLinkWithRenderer {
                field: column.field.clone(),
            });
        }
        if parts.len() == 1 {
            // A relationship column lists the linked records' labels, whatever
            // blueprints they belong to.
            if let Some(relationship) = attributes.iter().find(|attribute| {
                attribute.code == parts[0] && attribute.value_type == ValueType::Relationship
            }) {
                validate_suffix(
                    TABLE_VIEW,
                    &column.field,
                    column.suffix.as_deref(),
                    Some(relationship.value_type),
                    attributes,
                )?;
                continue;
            }
            let attribute = validate_view_field(TABLE_VIEW, parts[0], attributes, false)?;
            validate_suffix(
                TABLE_VIEW,
                &column.field,
                column.suffix.as_deref(),
                Some(attribute.value_type),
                attributes,
            )?;
            // A local value belongs to the row itself, which has nothing to link to.
            if column.link {
                return Err(BlueprintError::TableColumnLinkRequiresRelationship {
                    field: column.field.clone(),
                });
            }
            // A local scalar column also checks the component's value type.
            validate_component(
                table_component,
                TABLE_VIEW,
                "table",
                Some(attribute.value_type),
            )?;
        } else {
            let relationship = parts[0];
            let attribute = attributes
                .iter()
                .find(|attribute| attribute.code == relationship)
                .ok_or_else(|| BlueprintError::UnknownViewField {
                    view: TABLE_VIEW.to_owned(),
                    field: relationship.to_owned(),
                })?;
            if attribute.value_type != ValueType::Relationship {
                return Err(BlueprintError::TableColumnRelationshipRequired {
                    field: column.field.clone(),
                });
            }
            // The leaf's type is known once the path is resolved on save.
            validate_suffix(
                TABLE_VIEW,
                &column.field,
                column.suffix.as_deref(),
                None,
                attributes,
            )?;
        }
    }
    Ok(())
}

/// Separates the hops of a label path such as `product.name`.
const LABEL_PATH_SEPARATOR: char = '.';

/// Checks the local part of a `dropdown_option` path such as `product.name`:
/// one to three hops and a leaf, all codes, the first a relationship of this
/// blueprint with `cardinality: one`. The later hops and the leaf are resolved
/// against the published target blueprints when the blueprint is saved.
fn validate_label_path(
    path: &str,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    single_valued_path_start(path, attributes).map_err(|error| match error {
        PathStartError::UnknownField(field) => BlueprintError::UnknownViewField {
            view: DROPDOWN_OPTION_VIEW.to_owned(),
            field,
        },
        PathStartError::Invalid => BlueprintError::InvalidDropdownOptionPath(path.to_owned()),
    })
}

/// Why the local part of a single-valued path is invalid.
enum PathStartError {
    /// The blueprint has no attribute named by the first segment.
    UnknownField(String),
    Invalid,
}

/// Checks the local part of a path that reads one value, as label and
/// suffix paths do: a scalar attribute of this blueprint, or one to three
/// hops and a leaf, all codes, the first a relationship with `cardinality:
/// one`. The later hops and the leaf are resolved against the published
/// target blueprints when the blueprint is saved.
fn single_valued_path_start(
    path: &str,
    attributes: &[EffectiveAttribute],
) -> Result<(), PathStartError> {
    let parts: Vec<_> = path.split(LABEL_PATH_SEPARATOR).collect();
    if parts.len() > MAX_RELATIONSHIP_HOPS + 1
        || parts
            .iter()
            .any(|part| !attricat_validation::is_valid_code(part))
    {
        return Err(PathStartError::Invalid);
    }
    let first = attributes
        .iter()
        .find(|attribute| attribute.code == parts[0])
        .ok_or_else(|| PathStartError::UnknownField(parts[0].to_owned()))?;
    let valid = if parts.len() == 1 {
        first.value_type.is_scalar()
    } else {
        first.value_type == ValueType::Relationship
            && first.cardinality == Some(attricat_domain::attribute_options::Cardinality::One)
    };
    if !valid {
        return Err(PathStartError::Invalid);
    }
    Ok(())
}

/// A `grid` sets from 1 to [`MAX_GRID_COLUMNS`] columns, or omits `columns`.
fn validate_grid_columns(view: &str, columns: Option<u8>) -> Result<(), BlueprintError> {
    match columns {
        Some(columns) if !(1..=MAX_GRID_COLUMNS).contains(&columns) => {
            Err(BlueprintError::InvalidGridColumns {
                view: view.to_owned(),
            })
        }
        _ => Ok(()),
    }
}

/// Checks a field's or column's `suffix`: one to [`MAX_SUFFIX_PATHS`]
/// distinct paths, each a local scalar or a single-valued relationship path,
/// on a `number` or `integer` value. `value_type` is `None` for a
/// relationship-path column, whose leaf is checked when the blueprint is
/// saved.
fn validate_suffix(
    view: &str,
    field: &str,
    suffix: Option<&[String]>,
    value_type: Option<ValueType>,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    let Some(suffix) = suffix else {
        return Ok(());
    };
    if value_type.is_some_and(|value_type| !value_type.is_numeric()) {
        return Err(BlueprintError::SuffixRequiresNumber {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    let mut unique = HashSet::new();
    if suffix.is_empty()
        || suffix.len() > MAX_SUFFIX_PATHS
        || !suffix.iter().all(|path| unique.insert(path))
    {
        return Err(BlueprintError::InvalidSuffixList {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    for path in suffix {
        single_valued_path_start(path, attributes).map_err(|error| match error {
            PathStartError::UnknownField(unknown) => BlueprintError::UnknownViewField {
                view: view.to_owned(),
                field: unknown,
            },
            PathStartError::Invalid => BlueprintError::InvalidSuffixPath {
                view: view.to_owned(),
                field: field.to_owned(),
                path: path.clone(),
            },
        })?;
    }
    Ok(())
}

/// Checks the local part of a browse path: one to three relationship hops,
/// the first of which this blueprint declares. A one-hop path may link to
/// several blueprints; on a longer path each hop needs a single target
/// blueprint and `cardinality: one`, as for sortable
/// relationship table paths. Hops past the first are resolved against the
/// published target blueprints when the blueprint is saved.
fn validate_browse_by_path(
    path: &str,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    let invalid = || BlueprintError::InvalidBrowseByField(path.to_owned());
    let hops: Vec<_> = path.split('.').collect();
    if hops.len() > MAX_RELATIONSHIP_HOPS
        || hops
            .iter()
            .any(|hop| validate_code(hop, "views.explorer browse_by").is_err())
    {
        return Err(invalid());
    }
    let first = attributes
        .iter()
        .find(|attribute| attribute.code == hops[0])
        .ok_or_else(invalid)?;
    // A single field may link to several blueprints, whose records the rail
    // lists together; a path continues through one.
    if !browse_hop(
        first.value_type,
        first.target_blueprint.as_deref(),
        &first.target_blueprints,
        first.cardinality,
        hops.len(),
    ) {
        return Err(invalid());
    }
    Ok(())
}

fn validate_view_field<'a>(
    view: &str,
    field: &str,
    attributes: &'a [EffectiveAttribute],
    relationship: bool,
) -> Result<&'a EffectiveAttribute, BlueprintError> {
    let attribute = attributes
        .iter()
        .find(|attribute| attribute.code == field)
        .ok_or_else(|| BlueprintError::UnknownViewField {
            view: view.to_owned(),
            field: field.to_owned(),
        })?;
    if relationship && attribute.value_type != ValueType::Relationship {
        return Err(BlueprintError::NonRelationshipViewField {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    if !relationship && attribute.value_type == ValueType::Relationship {
        return Err(BlueprintError::NonScalarViewField {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    // The owned records are listed in a table on the record's page.
    if attribute.value_type == ValueType::OwnedRecords && view != DETAIL_VIEW {
        return Err(BlueprintError::OwnedRecordsOutsideDetail {
            view: view.to_owned(),
            field: field.to_owned(),
        });
    }
    Ok(attribute)
}

fn validate_non_data_component(
    component: Option<&ComponentReference>,
) -> Result<(), BlueprintError> {
    if component.is_some() {
        return Err(BlueprintError::ComponentOnNonDataBlock);
    }
    Ok(())
}

fn validate_stack_component(
    component: Option<&ComponentReference>,
    view: &str,
    children: &[ViewNode],
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    validate_component(component, view, "stack", None)?;
    if component.is_none() {
        return Ok(());
    }
    if view != DETAIL_VIEW {
        return Err(BlueprintError::StackComponentOutsideDetail {
            view: view.to_owned(),
        });
    }
    let Some(ViewNode::Field { field, .. }) = children.first() else {
        return Err(BlueprintError::StackComponentInvalidFirstChild {
            view: view.to_owned(),
        });
    };
    validate_view_field(view, field, attributes, false)?;
    if children[1..]
        .iter()
        .any(|child| !matches!(child, ViewNode::Text { .. } | ViewNode::Field { .. }))
    {
        return Err(BlueprintError::StackComponentInvalidChild {
            view: view.to_owned(),
        });
    }
    Ok(())
}
