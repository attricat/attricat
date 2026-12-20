import { blueprintKinds } from '../blueprints/constants';
import { viewBlockTypes } from '../views/schemas';
import type { NewAttribute } from './components/AddAttributeDialog';
import { fieldKinds } from './constants';
import { addAttribute } from './definitionEdits';
import { appendListPath, insertBlock } from './layoutEdits';
import { addTableColumn, setDropdownFields } from './viewEdits';
import type { VisualBlueprint } from './visualModel';

/**
 * Adds an attribute to a definition the way the visual editor does: at the
 * end of `attributes`, on the record page layout when there is one, and as
 * the picker label when the record has none and this is its first text.
 * With `showInTable` it also gets a column in a configured Explorer table,
 * which would otherwise leave the new field out.
 */
export const withNewAttribute = (
  definition: string,
  blueprint: VisualBlueprint,
  attribute: NewAttribute,
  { showInTable = false }: { showInTable?: boolean } = {},
) => {
  let next = addAttribute(definition, attribute);
  const layout = blueprint.views.detail;
  const appendTo =
    layout && appendListPath(layout.type, layout.groups?.length ?? 0);
  if (appendTo)
    next = insertBlock(next, appendTo, {
      field: attribute.code,
      type:
        attribute.kind === fieldKinds.link
          ? viewBlockTypes.relationshipList
          : viewBlockTypes.field,
    });
  if (
    blueprint.kind === blueprintKinds.record &&
    !blueprint.views.dropdownOption?.fields.length &&
    attribute.kind === fieldKinds.text
  )
    next = setDropdownFields(next, [attribute.code]);
  if (
    showInTable &&
    blueprint.views.table?.columns?.length &&
    attribute.kind !== fieldKinds.link
  )
    next = addTableColumn(next, attribute.code);
  return next;
};
