import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, TableCell, TableRow } from '@mui/material';
import { CheckIcon, XIcon } from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import { compactIconSize } from '../../../components/iconSizes';
import {
  createRecord,
  type Attribute,
  type BlueprintWithAttributes,
} from '../../records/api';
import { CompactFieldsContext } from '../../records/components/compactFields';
import { RelationshipScopeContext } from '../../records/components/relationshipScope';
import {
  useDefaultFromSuggestions,
  useFormAssistSuggestions,
  useFormSuggestions,
  useSuggestionNotes,
} from '../../records/components/useFormSuggestions';
import { attributeValueTypes } from '../../records/valueTypes';
import { invalidateRecordSearches } from '../../records/invalidateRecord';
import { rowActionsCellSx } from './cellEditorSx';
import { useSuffixValues } from '../../records/useSuffixValues';
import { columnSuffixPaths, type ColumnSuffixes } from '../suffixes';
import { incomingRowModel } from './incomingRowModel';
import { IncomingRowCells } from './IncomingRowCells';

const noValues: Readonly<Record<string, string>> = {};

/**
 * A row for a new record linking to the page's record, typed into the
 * table's cells. Enter or the save button creates it with the link set, and
 * the row empties for the next one; Escape or discard closes it.
 */
export const NewIncomingRow = ({
  blueprint,
  columns,
  contextId,
  field,
  name,
  onClose,
  recordId,
  suffixes,
}: {
  /** The linking records' blueprint, as the table's rows were read with. */
  blueprint: BlueprintWithAttributes;
  columns: readonly Attribute[];
  contextId: string | null;
  /** The relationship linking the new record to the page's record. */
  field: string;
  name: string;
  onClose: () => void;
  recordId: string;
  /** The source table view's column suffix paths, by attribute. */
  suffixes: ColumnSuffixes;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const row = useRef<HTMLTableRowElement>(null);
  const [fields, setFieldState] = useState(noValues);
  // Suggestions arrive outside renders, so they read and write the latest
  // fields through this ref.
  const latestFields = useRef(fields);
  const setFields = (next: Readonly<Record<string, string>>) => {
    latestFields.current = next;
    setFieldState(next);
  };
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string>();
  // Starts again in the first cell when the row opens and after each save.
  const [round, setRound] = useState(0);
  const model = incomingRowModel({ blueprint, columns, contextId, field });
  const { link } = model;
  const values = { ...fields, [field]: recordId };
  // Number cells show the unit of the relationships chosen in the row, read
  // from each target before the record exists.
  const suffixValues = useSuffixValues({
    blueprint: blueprint.blueprint,
    paths: columnSuffixPaths(suffixes),
    contextId,
    fields: values,
  });
  // The row is a new record: it previews the blueprint's `default_from`
  // values and runs its form assists, as the record form does. The link to
  // the page's record is set from the start, so defaults from it show at once.
  const getFields = () => ({ ...latestFields.current, [field]: recordId });
  const suggestions = useFormSuggestions({
    getFields,
    // The link is not a cell; the row adds it on save.
    setFields: (next) =>
      setFields(
        Object.fromEntries(
          Object.entries(next).filter(([code]) => code !== field),
        ),
      ),
  });
  const suggestDefaults = useDefaultFromSuggestions({
    blueprint,
    contextId,
    enabled: true,
    getFields,
    offer: suggestions.offer,
  });
  const assistFieldChanged = useFormAssistSuggestions({
    blueprint,
    contextId,
    enabled: true,
    getFields,
    suggestions,
  });
  const suggestionNotes = useSuggestionNotes(suggestions.suggestions);
  useEffect(() => {
    if (link) {
      suggestDefaults(link, recordId);
      // The link is not a cell, so assists watching it run from here.
      assistFieldChanged(link.code);
    }
    // Once per opened row and per saved record.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [round]);

  useLayoutEffect(() => {
    row.current
      ?.querySelector<HTMLElement>('input:not([type="hidden"]), button')
      ?.focus();
  }, [round]);

  const create = useMutation({
    meta: { toast: false },
    mutationFn: () =>
      createRecord({
        blueprint: {
          code: blueprint.blueprint.code,
          version: blueprint.blueprint.version,
        },
        // A suggested value of a field without a column is submitted too, as
        // the row showed nothing to change it.
        values: model.recordValues(
          values,
          (code) => suggestions.suggestions[code] !== undefined,
        ),
      }),
    onSuccess: () => {
      setFields(noValues);
      suggestions.reset();
      setRound((count) => count + 1);
      // The row is free for the next record while the searches refetch.
      void invalidateRecordSearches(client);
    },
  });

  const save = () => {
    if (!link || create.isPending) return;
    const validation = model.validate(values);
    setFieldErrors(validation.fieldErrors);
    setFormError(validation.formError);
    if (Object.keys(validation.fieldErrors).length > 0 || validation.formError)
      return;
    create.mutate();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLTableRowElement>) => {
    // Escape inside an open list or dialog closes that, not the row.
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    } else if (
      event.key === 'Enter' &&
      event.target instanceof HTMLInputElement &&
      event.target.getAttribute('aria-expanded') !== 'true'
    ) {
      event.preventDefault();
      save();
    }
  };

  const colSpan = columns.length + 1;
  return (
    <>
      <RelationshipScopeContext value={values}>
        <CompactFieldsContext value>
          <TableRow
            aria-label={t('views.incomingTable.newRow', { name })}
            onKeyDown={onKeyDown}
            ref={row}
            selected
          >
            <IncomingRowCells
              columns={columns}
              contextId={contextId}
              disabled={create.isPending}
              fieldErrors={fieldErrors}
              // The link is not a cell, but movements read it.
              fields={values}
              model={model}
              onChange={(attribute, value) => {
                setFields({
                  ...latestFields.current,
                  [attribute.code]: value,
                });
                if (attribute.value_type === attributeValueTypes.relationship)
                  suggestDefaults(attribute, value);
                else suggestions.markEdited(attribute.code);
                assistFieldChanged(attribute.code);
                setFieldErrors((current) => {
                  const next = { ...current };
                  delete next[attribute.code];
                  return next;
                });
              }}
              suffixes={suffixes}
              suffixValues={suffixValues}
              suggestionNotes={suggestionNotes}
            />
            <TableCell align="right" sx={rowActionsCellSx}>
              <LabeledIconButton
                label={t('views.incomingTable.saveNew', { name })}
                onClick={save}
                size="small"
              >
                <CheckIcon size={compactIconSize} />
              </LabeledIconButton>
              <LabeledIconButton
                label={t('views.incomingTable.discardNew', { name })}
                onClick={onClose}
                size="small"
              >
                <XIcon size={compactIconSize} />
              </LabeledIconButton>
            </TableCell>
          </TableRow>
        </CompactFieldsContext>
      </RelationshipScopeContext>
      {(create.error || formError) && (
        <TableRow>
          <TableCell colSpan={colSpan}>
            {formError ? (
              <Alert severity="error">{formError}</Alert>
            ) : (
              <ApiErrorAlert error={create.error} />
            )}
          </TableCell>
        </TableRow>
      )}
    </>
  );
};
