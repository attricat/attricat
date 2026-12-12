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
  starRatingDisplay: 'attricat.star_rating_display',
  starRatingEdit: 'attricat.star_rating_edit',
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
/** Between the columns and blocks of a layout that edits fields. */
export const VIEW_EDIT_LAYOUT_SPACING = 8;
/**
 * Between the rows of a layout that edits fields: labelled beside their
 * values, they need no room for a floating label, and show their help text
 * only while in use.
 */
export const VIEW_FIELD_ROW_SPACING = 2;
/** Space between a tab strip and its panel, clear of a first floating label. */
export const VIEW_TAB_PANEL_SPACING = 2;
export const VIEW_EDIT_TAB_PANEL_SPACING = 5;
/** Columns a `grid` block shows on wide screens when it sets none. */
export const DEFAULT_GRID_COLUMNS = 2;
/** The most columns a `grid` block may set, as the API enforces. */
export const MAX_GRID_COLUMNS = 4;
/** Columns a wider grid keeps on medium screens before its full count. */
export const MEDIUM_GRID_COLUMNS = 2;

/**
 * The narrowest a field gets before its label moves beside its value, in
 * pixels; narrower, the label stays above.
 */
export const SIDE_LABEL_MIN_FIELD_WIDTH = 480;
/** The label column of a field with its label beside its value; longer labels wrap. */
export const SIDE_LABEL_COLUMN = '12rem';
/** Room between a side label and its value. */
export const SIDE_LABEL_GAP = 3;
