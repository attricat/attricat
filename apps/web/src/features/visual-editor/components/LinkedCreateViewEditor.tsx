import { Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { attributeLabel } from '../../records/recordDisplay';
import {
  addLinkedCreateAction,
  moveLinkedCreateAction,
  removeLinkedCreateAction,
} from '../viewEdits';
import type { LinkedCreateAction } from '../viewModel';
import { definitionKeys, maxLinkedCreateActions, viewKeys } from '../constants';
import { viewBlockTypes } from '../../views/schemas';
import type { CatalogueBlueprint } from '../fieldPaths';
import { relationshipKey } from '../layoutModel';
import { IncomingRelationshipPicker } from './IncomingRelationshipPicker';
import { SortableList } from './SortableList';

/**
 * "New …" items of the record page's Actions menu, each creating a record
 * of another blueprint already linked to this one.
 */
export const LinkedCreateViewEditor = ({
  actions,
  blueprintCode,
  catalogue,
  definition,
  disabled,
  onChange,
}: {
  actions: readonly LinkedCreateAction[];
  blueprintCode: string;
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  definition: string;
  disabled: boolean;
  onChange: (definition: string) => void;
}) => {
  const { t } = useTranslation();
  const full = actions.length >= maxLinkedCreateActions;
  const sourceName = (code: string) => catalogue.get(code)?.name ?? code;
  return (
    <Stack spacing={2}>
      {actions.length > 0 && (
        <SortableList
          disabled={disabled}
          items={actions.map((action) => {
            const attribute = catalogue
              .get(action.sourceBlueprint)
              ?.attributes.find(({ code }) => code === action.field);
            return {
              id: relationshipKey(action),
              label: t('blueprintVisual.views.linkedCreate.action', {
                blueprint: sourceName(action.sourceBlueprint),
              }),
              secondary: t('blueprintVisual.views.linkedCreate.through', {
                field: attribute ? attributeLabel(attribute) : action.field,
              }),
            };
          })}
          label={t('blueprintVisual.views.linkedCreate.actions')}
          yamlPath={[
            definitionKeys.views,
            viewBlockTypes.linkedCreate,
            viewKeys.actions,
          ]}
          onMove={(from, to) =>
            onChange(moveLinkedCreateAction(definition, from, to))
          }
          onRemove={(index) =>
            onChange(removeLinkedCreateAction(definition, index))
          }
        />
      )}
      <IncomingRelationshipPicker
        addLabel={t('blueprintVisual.views.linkedCreate.add')}
        blueprintCode={blueprintCode}
        catalogue={catalogue}
        disabled={disabled || full}
        onAdd={(action) => onChange(addLinkedCreateAction(definition, action))}
        sourceLabel={t('blueprintVisual.views.linkedCreate.source')}
        taken={new Set(actions.map(relationshipKey))}
      />
    </Stack>
  );
};
