export const VIEW_COMPONENT_VERSION = 1;

export const VIEW_COMPONENT_IDS = {
  colorDisplay: 'attricat.color_display',
  colorEdit: 'attricat.color_edit',
  emailDisplay: 'attricat.email_display',
  emailEdit: 'attricat.email_edit',
  urlDisplay: 'attricat.url_display',
  urlEdit: 'attricat.url_edit',
  markdownDisplay: 'attricat.markdown_display',
  markdownEdit: 'attricat.markdown_edit',
  fieldDisplay: 'attricat.field_display',
  fieldEdit: 'attricat.field_edit',
  phoneDisplay: 'attricat.phone_display',
  phoneEdit: 'attricat.phone_edit',
  incomingRelationshipListDisplay:
    'attricat.incoming_relationship_list_display',
  relationshipHierarchy: 'attricat.relationship_hierarchy',
  relationshipListDisplay: 'attricat.relationship_list_display',
  relationshipListEdit: 'attricat.relationship_list_edit',
  tableDisplay: 'attricat.table_display',
  tableEdit: 'attricat.table_edit',
  tableImage: 'attricat.table_image',
} as const;

export const HIERARCHY_PARENT_FIELD_PROP = 'parent_field';
export const ROOT_NODE_KEY = 'root';
export const TABLE_IMAGE_SIZE = 48;
export const VIEW_SECTION_PADDING = 2.5;
/** A tab's height without an icon; a marked tab keeps it despite its icon. */
export const VIEW_TAB_MIN_HEIGHT = 48;
export const VIEW_LAYOUT_SPACING = 2;
/** Rows of editable fields need room for their floating labels and help text. */
export const VIEW_EDIT_LAYOUT_SPACING = 8;
/** Space between a tab strip and its panel, clear of a first floating label. */
export const VIEW_TAB_PANEL_SPACING = 2;
export const VIEW_EDIT_TAB_PANEL_SPACING = 5;
/** Columns a `grid` block shows on wide screens when it sets none. */
export const DEFAULT_GRID_COLUMNS = 2;
/** The most columns a `grid` block may set, as the API enforces. */
export const MAX_GRID_COLUMNS = 4;
/** Columns a wider grid keeps on medium screens before its full count. */
export const MEDIUM_GRID_COLUMNS = 2;
