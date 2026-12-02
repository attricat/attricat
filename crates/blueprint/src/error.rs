use thiserror::Error;

#[derive(Debug, Error)]
pub enum BlueprintError {
    #[error("invalid YAML: {0}")]
    Yaml(#[from] attricat_yaml::Error),
    #[error("unsupported format version {0}")]
    UnsupportedFormatVersion(u32),
    #[error("{0} must not be empty")]
    EmptyField(&'static str),
    #[error("{field} must be at most {max} characters")]
    FieldTooLong { field: &'static str, max: usize },
    #[error("blueprints must define at least one attribute")]
    EmptyAttributes,
    #[error("include alias '{0}' is duplicated")]
    DuplicateIncludeAlias(String),
    #[error("attribute code '{0}' is duplicated")]
    DuplicateAttributeCode(String),
    #[error("blueprints cannot declare rules; create rules separately with POST /rules")]
    EmbeddedRules,
    #[error("invalid connector job: {0}")]
    InvalidConnectorJob(String),
    #[error("publication retain_on_edit_roles contains duplicate role '{0}'")]
    DuplicatePublicationRole(String),
    #[error("{field} must contain only ASCII letters, numbers, hyphens, and underscores")]
    InvalidCode { field: &'static str },
    #[error("attribute '{0}' must define exactly one of value_type or from")]
    InvalidAttributeDeclaration(String),
    #[error("attribute '{code}' selects invalid source '{selection}'")]
    InvalidSelection { code: String, selection: String },
    #[error("attribute '{0}' references an unknown include alias")]
    UnknownIncludeAlias(String),
    #[error("attribute '{attribute}' is not exposed by include '{alias}'")]
    UnknownIncludedAttribute { alias: String, attribute: String },
    #[error("resolved include '{0}' is missing or does not match its declaration")]
    InvalidResolvedInclude(String),
    #[error("record blueprints must define views.dropdown_option")]
    MissingDropdownOptionView,
    #[error("views.dropdown_option must define at least one field")]
    EmptyDropdownOptionFields,
    #[error("invalid view extensions: {0}")]
    InvalidViewExtensions(String),
    #[error("explorer views must be named views.explorer on a record blueprint")]
    InvalidExplorerView,
    #[error("views.edit is no longer supported; records are edited on the detail view")]
    EditViewRemoved,
    #[error(
        "views.explorer browse_by '{0}' must be false, a relationship, or a path of up to three relationships to a single target blueprint with cardinality: one"
    )]
    InvalidBrowseByField(String),
    #[error("views.dropdown_option contains duplicate field '{0}'")]
    DuplicateDropdownOptionField(String),
    #[error("page_title views must be named views.page_title on a record blueprint")]
    InvalidPageTitleView,
    #[error("views.page_title must define at least one field")]
    EmptyPageTitleFields,
    #[error("views.page_title contains duplicate field '{0}'")]
    DuplicatePageTitleField(String),
    #[error("quick_create views must be named views.quick_create on a record blueprint")]
    InvalidQuickCreateView,
    #[error("views.quick_create must define at least one field")]
    EmptyQuickCreateFields,
    #[error("views.quick_create contains duplicate field '{0}'")]
    DuplicateQuickCreateField(String),
    #[error(
        "views.quick_create field '{0}' must be an attribute people set: not readonly, generated, a balance, or owned_records"
    )]
    NonWritableQuickCreateField(String),
    #[error("linked_create views must be named views.linked_create on a record blueprint")]
    InvalidLinkedCreateView,
    #[error("views.linked_create must define at least one action")]
    EmptyLinkedCreateActions,
    #[error("views.linked_create may define at most {max} actions")]
    TooManyLinkedCreateActions { max: usize },
    #[error("views.linked_create contains duplicate action '{source_blueprint}.{field}'")]
    DuplicateLinkedCreateAction {
        source_blueprint: String,
        field: String,
    },
    #[error("attribute '{0}' has an invalid tag")]
    InvalidAttributeTag(String),
    #[error("attribute '{code}' has unsupported value type '{value_type}'")]
    UnsupportedValueType { code: String, value_type: String },
    #[error("attribute '{code}' cannot define a value schema for relationship values")]
    RelationshipValueSchema { code: String },
    #[error("attribute '{code}' can only define a default value for scalar values")]
    DefaultValueOnNonScalarAttribute { code: String },
    #[error("attribute '{code}' has an invalid default_from: {message}")]
    InvalidDefaultFrom { code: String, message: String },
    #[error("attribute '{code}' has an invalid generated value: {message}")]
    InvalidGeneratedAttribute { code: String, message: String },
    #[error("attribute '{code}' has an invalid balance: {message}")]
    InvalidBalanceAttribute { code: String, message: String },
    #[error("movement '{movement}' is invalid: {message}")]
    InvalidMovement { movement: String, message: String },
    #[error("relationship attribute '{code}' has an invalid target_scope: {message}")]
    InvalidTargetScope { code: String, message: String },
    #[error("relationship attribute '{code}' has an invalid picker_filter: {message}")]
    InvalidPickerFilter { code: String, message: String },
    #[error("file attribute '{0}' has an invalid file policy")]
    InvalidFilePolicy(String),
    #[error("relationship attribute '{0}' has an invalid cardinality")]
    InvalidRelationshipCardinality(String),
    #[error("relationship attribute '{code}' has invalid target blueprints: {message}")]
    InvalidTargetBlueprints { code: String, message: String },
    #[error("relationship attribute '{code}' has an invalid hierarchy: {message}")]
    InvalidRelationshipHierarchy { code: String, message: String },
    #[error("duplicate is invalid: {0}")]
    InvalidDuplicatePolicy(String),
    #[error("owned_records attribute '{code}' is invalid: {message}")]
    InvalidOwnedRecords { code: String, message: String },
    #[error(
        "view '{view}' places owned_records field '{field}', which only a detail field without an editor shows"
    )]
    OwnedRecordsOutsideDetail { view: String, field: String },
    #[error("unique key '{key}' is invalid: {message}")]
    InvalidUniqueKey { key: String, message: String },
    #[error("{field} is not valid JSON Schema: {message}")]
    InvalidJsonSchema { field: String, message: String },
    #[error("only record blueprints can define a record schema")]
    RecordSchemaOnMixin,
    #[error("record schema {keyword} references unknown attribute '{attribute}'")]
    RecordSchemaUnknownAttribute {
        keyword: &'static str,
        attribute: String,
    },
    #[error("attribute '{code}' has invalid context_fallback '{context_fallback}'")]
    InvalidContextFallback {
        code: String,
        context_fallback: String,
    },
    #[error("attribute '{code}' has invalid context_editable '{context_editable}'")]
    InvalidContextEditable {
        code: String,
        context_editable: String,
    },
    #[error(
        "component id '{0}' must contain lowercase underscore-separated segments joined by dots"
    )]
    InvalidComponentId(String),
    #[error("component '{id}' has invalid version '{version}'")]
    InvalidComponentVersion { id: String, version: u32 },
    #[error("component '{id}' version '{version}' is not in the manifest")]
    UnknownComponent { id: String, version: u32 },
    #[error("component '{id}' cannot be used in {placement}")]
    InvalidComponentPlacement { id: String, placement: &'static str },
    #[error("component '{id}' does not support attribute value type '{value_type}'")]
    InvalidComponentValueType { id: String, value_type: String },
    #[error("component '{id}' does not support the '{capability}' capability")]
    MissingComponentCapability {
        id: String,
        capability: &'static str,
    },
    #[error("component '{id}' has unsupported prop '{prop}'")]
    InvalidComponentProp { id: String, prop: String },
    #[error(
        "component references are only allowed on table, field, relationship_list, incoming_relationship_list, and stack blocks"
    )]
    ComponentOnNonDataBlock,
    #[error("stack component in view '{view}' can only be used in views.detail")]
    StackComponentOutsideDetail { view: String },
    #[error("stack component in view '{view}' must have a scalar field as its first child")]
    StackComponentInvalidFirstChild { view: String },
    #[error(
        "stack component in view '{view}' only allows text and scalar field children after the first child"
    )]
    StackComponentInvalidChild { view: String },
    #[error("view '{view}' references unknown attribute '{field}'")]
    UnknownViewField { view: String, field: String },
    #[error("view '{view}' field '{field}' must be scalar")]
    NonScalarViewField { view: String, field: String },
    #[error(
        "views.dropdown_option field '{0}' must be one to three relationships with cardinality: one followed by an attribute"
    )]
    InvalidDropdownOptionPath(String),
    #[error("table view must define columns")]
    EmptyTableColumns,
    #[error("table column '{field}' is invalid")]
    InvalidTableColumnPath { field: String },
    #[error("table column '{field}' is duplicated")]
    DuplicateTableColumn { field: String },
    #[error("table column '{field}' must begin with a relationship")]
    TableColumnRelationshipRequired { field: String },
    #[error("table column '{field}' can set link only on a relationship or relationship path")]
    TableColumnLinkRequiresRelationship { field: String },
    #[error("table column '{field}' cannot link and use a renderer")]
    TableColumnLinkWithRenderer { field: String },
    #[error(
        "views.{view} grid columns must be from 1 to {max}",
        max = crate::MAX_GRID_COLUMNS
    )]
    InvalidGridColumns { view: String },
    #[error("views.{view} field '{field}' can have a suffix only on a number or integer attribute")]
    SuffixRequiresNumber { view: String, field: String },
    #[error(
        "views.{view} field '{field}' suffix must list 1 to {max} distinct paths",
        max = crate::MAX_SUFFIX_PATHS
    )]
    InvalidSuffixList { view: String, field: String },
    #[error(
        "views.{view} field '{field}' suffix '{path}' must name a scalar attribute, or up to three relationships with cardinality: one and an attribute of the linked record"
    )]
    InvalidSuffixPath {
        view: String,
        field: String,
        path: String,
    },
    #[error("table column renderer props must be an object")]
    InvalidTableColumnRendererProps,
    #[error("view '{view}' field '{field}' may name an editor only in views.detail")]
    FieldEditorOutsideDetail { view: String, field: String },
    #[error("view '{view}' field '{field}' names an invalid editor")]
    InvalidFieldEditor { view: String, field: String },
    #[error("view '{view}' relationship_list '{field}' must be a relationship")]
    NonRelationshipViewField { view: String, field: String },
    #[error("view '{view}' hierarchy field '{field}' must target its own blueprint")]
    HierarchyFieldMustTargetOwnBlueprint { view: String, field: String },
    #[error("view '{view}' incoming_relationship_list label must not be empty")]
    EmptyIncomingRelationshipLabel { view: String },
    #[error("view '{view}' incoming_relationship_list must specify at least one relationship")]
    EmptyIncomingRelationships { view: String },
    #[error("view '{view}' incoming_relationship_list page_size must be greater than zero")]
    InvalidIncomingRelationshipPageSize { view: String },
    #[error("{location} has an invalid lexicon reference: {error}")]
    InvalidLexiconReference {
        location: String,
        error: attricat_lexicon::ReferenceError,
    },
    #[error("incoming_relationship_list can only be used in views.detail")]
    IncomingRelationshipListOutsideDetail,
    #[error("view '{view}' incoming_relationship_list is invalid: {message}")]
    InvalidIncomingRelationshipTable { view: String, message: String },
}
