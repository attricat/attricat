/** MUI's own padding inside an outlined input, around its value. */
export const outlinedInputPadding = { block: 16.5, inline: 14 } as const;

/**
 * Marks a field's label with the field's code, for a page that acts on a
 * click on it, such as the blueprint preview leading to the definition.
 */
export const fieldLabelAttribute = 'data-field-label';

/**
 * Marks a field whose helper text says where its value comes from or why it
 * cannot change, which shows at rest, unlike a hint.
 */
export const fieldStatusAttribute = 'data-field-status';

/** Padding around a field's type icon, in pixels, beside its label. */
export const fieldTypeIconPadding = 2;
/** Space between a field's type icon and its label text, in pixels. */
export const fieldLabelGap = 8;
