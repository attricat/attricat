import {
  Alert,
  Button,
  ListItemText,
  MenuItem,
  Stack,
  TextField,
} from '@mui/material';
import { CodeIcon, Trash2Icon } from 'lucide-react';
import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../../components/ConfirmDialog';
import { compactIconSize } from '../../../components/iconSizes';
import { attributeLabel } from '../../records/recordDisplay';
import { namedViews, viewBlockTypes } from '../../views/schemas';
import {
  fieldKinds,
  visualViewNames,
  type FieldKind,
  type VisualViewName,
} from '../constants';
import {
  browsePathOptions,
  columnPathOptions,
  useCatalogueBlueprints,
  type FieldPathOption,
} from '../fieldPaths';
import { removeView, setViewFields, setViewSeparator } from '../viewEdits';
import type { VisualBlueprint } from '../visualModel';
import { EditorSection } from './EditorSection';
import { ExplorerViewEditor } from './ExplorerViewEditor';
import { FieldListViewEditor } from './FieldListViewEditor';
import { LinkedCreateViewEditor } from './LinkedCreateViewEditor';
import { TableViewEditor } from './TableViewEditor';

/** Kinds whose value can be part of a record's label. */
const labelKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
  fieldKinds.status,
  fieldKinds.included,
]);

/** Kinds a quick-create form cannot ask for. */
const unwritableKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.ownedRecords,
  fieldKinds.other,
]);

/** A view every record blueprint needs, so it cannot be removed. */
const requiredView: VisualViewName = viewBlockTypes.dropdownOption;

/** The translation key of something said about view `name`. */
const viewText = (name: VisualViewName, text: string) =>
  `blueprintVisual.views.byName.${name}.${text}`;

/**
 * The record blueprint's views, one at a time: the dropdown chooses which,
 * and the editor below changes it.
 */
export const ViewsTab = ({
  blueprint,
  definition,
  onChange,
  onShowYaml,
  onViewChange,
  readOnly,
  view,
}: {
  blueprint: VisualBlueprint;
  definition: string;
  onChange: (definition: string) => void;
  onShowYaml: () => void;
  onViewChange: (view: VisualViewName) => void;
  readOnly: boolean;
  view: VisualViewName;
}) => {
  const { t } = useTranslation();
  const catalogue = useCatalogueBlueprints();
  const [removing, setRemoving] = useState(false);
  const { attributes, views } = blueprint;
  const defined = new Set(views.defined);
  const isDefined = defined.has(view);

  const attributeOptions = (keep: (kind: FieldKind) => boolean) =>
    attributes
      .filter(({ kind }) => keep(kind))
      .map((attribute) => ({
        label: attributeLabel(attribute),
        path: attribute.code,
      }));
  const columnOptions = useMemo(
    () => columnPathOptions(attributes, catalogue),
    [attributes, catalogue],
  );
  const browseOptions = useMemo(
    () => browsePathOptions(attributes, catalogue),
    [attributes, catalogue],
  );

  const fieldList = (
    name: VisualViewName,
    fields: readonly string[],
    options: readonly FieldPathOption[],
    separator?: { value?: string },
  ) => (
    <FieldListViewEditor
      disabled={readOnly}
      fields={fields}
      onFieldsChange={(next) => onChange(setViewFields(definition, name, next))}
      onSeparatorChange={
        separator &&
        ((value) => onChange(setViewSeparator(definition, name, value)))
      }
      options={options}
      separator={separator?.value}
    />
  );

  const editors: Record<VisualViewName, () => ReactNode> = {
    [viewBlockTypes.dropdownOption]: () =>
      fieldList(
        view,
        views.dropdownOption?.fields ?? [],
        attributeOptions((kind) => labelKinds.has(kind)),
        { value: views.dropdownOption?.separator },
      ),
    [viewBlockTypes.pageTitle]: () =>
      fieldList(
        view,
        views.pageTitle?.fields ?? [],
        attributeOptions((kind) => labelKinds.has(kind)),
        { value: views.pageTitle?.separator },
      ),
    [namedViews.detail]: () =>
      isDefined && (
        <Alert
          action={
            <Button
              color="inherit"
              onClick={onShowYaml}
              size="small"
              startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
              sx={{ whiteSpace: 'nowrap' }}
            >
              {t('blueprintVisual.editInYaml')}
            </Button>
          }
          severity="info"
        >
          {t('blueprintVisual.views.detailInYaml')}
        </Alert>
      ),
    [viewBlockTypes.table]: () => (
      <TableViewEditor
        blueprint={blueprint}
        columns={views.table?.columns ?? []}
        definition={definition}
        disabled={readOnly}
        onChange={onChange}
        options={columnOptions}
      />
    ),
    [viewBlockTypes.explorer]: () => (
      <ExplorerViewEditor
        definition={definition}
        disabled={readOnly}
        explorer={views.explorer}
        onChange={onChange}
        options={browseOptions}
      />
    ),
    [viewBlockTypes.quickCreate]: () =>
      fieldList(
        view,
        views.quickCreate?.fields ?? [],
        attributes
          .filter(
            (attribute) =>
              !attribute.readonly && !unwritableKinds.has(attribute.kind),
          )
          .map((attribute) => ({
            label: attributeLabel(attribute),
            path: attribute.code,
          })),
      ),
    [viewBlockTypes.linkedCreate]: () => (
      <LinkedCreateViewEditor
        actions={views.linkedCreate?.actions ?? []}
        blueprintCode={blueprint.code}
        catalogue={catalogue}
        definition={definition}
        disabled={readOnly}
        onChange={onChange}
      />
    ),
  };

  const otherKeys = {
    [viewBlockTypes.dropdownOption]: views.dropdownOption?.otherKeys,
    [viewBlockTypes.pageTitle]: views.pageTitle?.otherKeys,
    [namedViews.detail]: undefined,
    [viewBlockTypes.table]: views.table?.otherKeys,
    [viewBlockTypes.explorer]: views.explorer?.otherKeys,
    [viewBlockTypes.quickCreate]: views.quickCreate?.otherKeys,
    [viewBlockTypes.linkedCreate]: views.linkedCreate?.otherKeys,
  }[view];

  return (
    <Stack spacing={2}>
      <TextField
        label={t('blueprintVisual.views.choose')}
        onChange={(event) => onViewChange(event.target.value as VisualViewName)}
        select
        slotProps={{
          select: {
            renderValue: (value) =>
              t(viewText(value as VisualViewName, 'title')),
          },
        }}
        value={view}
      >
        {visualViewNames.map((name) => (
          <MenuItem key={name} value={name}>
            <ListItemText
              primary={t(viewText(name, 'title'))}
              secondary={
                defined.has(name)
                  ? t('blueprintVisual.views.defined')
                  : t('blueprintVisual.views.notDefined')
              }
            />
          </MenuItem>
        ))}
      </TextField>

      <EditorSection
        action={
          isDefined &&
          view !== requiredView && (
            <Button
              color="error"
              disabled={readOnly}
              onClick={() => setRemoving(true)}
              startIcon={<Trash2Icon aria-hidden size={compactIconSize} />}
              sx={{ flexShrink: 0, whiteSpace: 'nowrap' }}
            >
              {t('blueprintVisual.views.remove')}
            </Button>
          )
        }
        description={t(viewText(view, 'description'))}
        title={t(viewText(view, 'title'))}
      >
        <Stack spacing={2}>
          {!isDefined && (
            <Alert severity="info">{t(viewText(view, 'fallback'))}</Alert>
          )}
          {otherKeys && otherKeys.length > 0 && (
            <Alert severity="info">
              {t('blueprintVisual.settings.advancedKeys', {
                keys: otherKeys.join(', '),
              })}
            </Alert>
          )}
          {editors[view]()}
        </Stack>
      </EditorSection>

      {views.other.length > 0 && (
        <Alert
          action={
            <Button
              color="inherit"
              onClick={onShowYaml}
              size="small"
              startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
              sx={{ whiteSpace: 'nowrap' }}
            >
              {t('blueprintVisual.editInYaml')}
            </Button>
          }
          severity="info"
        >
          {t('blueprintVisual.views.otherViews', {
            views: views.other.join(', '),
          })}
        </Alert>
      )}

      {removing && (
        <ConfirmDialog
          confirmLabel={t('blueprintVisual.views.removeDialog.confirm')}
          destructive
          error={undefined}
          isPending={false}
          onClose={() => setRemoving(false)}
          onConfirm={() => {
            onChange(removeView(definition, view));
            setRemoving(false);
          }}
          title={t('blueprintVisual.views.removeDialog.title', {
            view: t(viewText(view, 'title')),
          })}
        >
          {t(viewText(view, 'fallback'))}
        </ConfirmDialog>
      )}
    </Stack>
  );
};
