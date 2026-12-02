import { useQuery } from '@tanstack/react-query';
import { Alert, Box, TableCell, TableRow, Typography } from '@mui/material';
import { Trash2Icon } from 'lucide-react';
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import { compactIconSize } from '../../../components/iconSizes';
import { lexiconText } from '../../lexicon/lexicon';
import { CompactFieldsContext } from '../../records/components/compactFields';
import { RelationshipScopeContext } from '../../records/components/relationshipScope';
import { useRecordFormSuggestions } from '../../records/components/useFormSuggestions';
import { useServerFieldErrors } from '../../records/components/useServerFieldErrors';
import { MAX_RECORD_BATCH_OPERATIONS } from '../../records/constants';
import { blueprintByCodeOptions } from '../../records/queryOptions';
import { useSuffixValues } from '../../records/useSuffixValues';
import { attributeValueTypes } from '../../records/valueTypes';
import type { IncomingRelationshipListNode } from '../schemas';
import {
  newStagedRow,
  StagedIncomingContext,
  stagedIncomingListKey,
  type StagedIncoming,
  type StagedIncomingList,
  type StagedIncomingRow,
} from '../stagedIncoming';
import {
  columnSuffixPaths,
  tableColumnSuffixes,
  type ColumnSuffixes,
} from '../suffixes';
import { rowActionsCellSx } from './cellEditorSx';
import { IncomingRowCells } from './IncomingRowCells';
import { AddIncomingRowButton, IncomingRowsTable } from './IncomingRowsTable';

/** One staged record's cells, kept in the new record's form state. */
const StagedRow = ({
  focusOnMount,
  list,
  listKey,
  name,
  number,
  onEnter,
  row,
  staged,
  suffixes,
}: {
  focusOnMount: boolean;
  list: StagedIncomingList;
  listKey: string;
  name: string;
  number: number;
  /** Enter in a cell; the form must not submit from a row. */
  onEnter: () => void;
  row: StagedIncomingRow;
  staged: StagedIncoming;
  suffixes: ColumnSuffixes;
}) => {
  const { t } = useTranslation();
  const element = useRef<HTMLTableRowElement>(null);
  const { blueprint, columns, field, model } = list;
  const { contextId } = staged;
  // Suggestions arrive outside renders, so they read and write the latest
  // fields through this ref.
  const latestFields = useRef(row.fields);
  const setFields = (next: Readonly<Record<string, string>>) => {
    latestFields.current = next;
    staged.updateRows(listKey, (rows) =>
      rows.map((candidate) =>
        candidate.key === row.key ? { ...candidate, fields: next } : candidate,
      ),
    );
  };
  // The record being created does not exist yet, so nothing reads from the
  // link: defaults copied from it are applied by the server on save.
  const getFields = () => ({ ...latestFields.current });
  const { suggestions, suggestDefaults, assistFieldChanged, suggestionNotes } =
    useRecordFormSuggestions({
      blueprint,
      contextId,
      enabled: true,
      getFields,
      setFields,
    });
  const suffixValues = useSuffixValues({
    blueprint: blueprint.blueprint,
    paths: columnSuffixPaths(suffixes),
    contextId,
    fields: row.fields,
  });
  const problem = staged.problems[row.key];
  const server = useServerFieldErrors(problem?.error, [...model.cells.keys()]);
  const fieldErrors = { ...server.fieldErrors, ...problem?.fieldErrors };

  useLayoutEffect(() => {
    if (!focusOnMount) return;
    element.current
      ?.querySelector<HTMLElement>('input:not([type="hidden"]), button')
      ?.focus();
  }, [focusOnMount]);

  const onKeyDown = (event: KeyboardEvent<HTMLTableRowElement>) => {
    if (event.defaultPrevented) return;
    if (
      event.key === 'Enter' &&
      !(event.ctrlKey || event.metaKey) &&
      event.target instanceof HTMLInputElement &&
      event.target.getAttribute('aria-expanded') !== 'true'
    ) {
      event.preventDefault();
      onEnter();
    }
  };

  const label = t('views.incomingTable.stagedRow', { name, number });
  return (
    <>
      <RelationshipScopeContext value={row.fields}>
        <CompactFieldsContext value>
          <TableRow
            aria-label={label}
            data-staged-row={row.key}
            onKeyDown={onKeyDown}
            ref={element}
          >
            <IncomingRowCells
              columns={columns}
              contextId={contextId}
              disabled={staged.disabled}
              fieldErrors={fieldErrors}
              // The link is not a cell, but movements read it.
              fields={{ ...row.fields, [field]: staged.parentId }}
              model={model}
              onChange={(attribute, value) => {
                setFields({ ...latestFields.current, [attribute.code]: value });
                if (attribute.value_type === attributeValueTypes.relationship)
                  suggestDefaults(attribute, value);
                else suggestions.markEdited(attribute.code);
                assistFieldChanged(attribute.code);
                server.markEdited(attribute.code);
                staged.clearProblem(row.key, attribute.code);
              }}
              suffixes={suffixes}
              suffixValues={suffixValues}
              suggestionNotes={suggestionNotes}
            />
            <TableCell align="right" sx={rowActionsCellSx}>
              <LabeledIconButton
                label={t('views.incomingTable.removeStaged', { name, number })}
                // Rows stay while they are being saved.
                onClick={() => {
                  if (staged.disabled) return;
                  staged.updateRows(listKey, (rows) =>
                    rows.filter((candidate) => candidate.key !== row.key),
                  );
                }}
                size="small"
              >
                <Trash2Icon size={compactIconSize} />
              </LabeledIconButton>
            </TableCell>
          </TableRow>
        </CompactFieldsContext>
      </RelationshipScopeContext>
      {(problem?.formError || problem?.error) && (
        <TableRow>
          <TableCell colSpan={columns.length + 1}>
            {problem.formError ? (
              <Alert severity="error">{problem.formError}</Alert>
            ) : (
              <ApiErrorAlert
                error={problem.error}
                violations={server.unplaced}
              />
            )}
          </TableCell>
        </TableRow>
      )}
    </>
  );
};

/**
 * An editable incoming table on a record that is being created, such as a new
 * order's lines. Its rows are kept with the form and created together with
 * the record, linked to it.
 */
export const StagedIncomingTable = ({
  node,
}: {
  node: IncomingRelationshipListNode;
}) => {
  const { t } = useTranslation();
  const staged = useContext(StagedIncomingContext);
  const relationship = node.relationships[0];
  const listKey = stagedIncomingListKey(relationship);
  // Shares the query the form's staged lists are built from.
  const source = useQuery(
    blueprintByCodeOptions(relationship.source_blueprint),
  );
  // Rows added from here take focus; restored ones do not.
  const [focusKey, setFocusKey] = useState<string>();
  if (!staged) return null;
  const list = staged.lists.get(listKey);
  const rows = staged.rows[listKey] ?? [];
  const name = list ? lexiconText(list.blueprint.blueprint.name) : '';
  const label = lexiconText(node.label);
  const suffixes = tableColumnSuffixes(list?.blueprint.blueprint.views.table);
  const addRow = () => {
    if (staged.full) return;
    const row = newStagedRow();
    setFocusKey(row.key);
    staged.updateRows(listKey, (current) => [...current, row]);
  };

  return (
    <Box component="section" aria-label={label}>
      <Box sx={{ mb: 1 }}>
        <Typography component="h3" variant="subtitle1">
          {label}
        </Typography>
        <Typography color="textSecondary" variant="body2">
          {t('views.incomingTable.stagedHint')}
        </Typography>
      </Box>
      {staged.full && (
        <Alert severity="info" sx={{ mb: 1 }}>
          {t('views.incomingTable.stagedFull', {
            count: MAX_RECORD_BATCH_OPERATIONS,
          })}
        </Alert>
      )}
      {source.error && <ApiErrorAlert error={source.error} />}
      {list && (
        <IncomingRowsTable
          columns={list.columns}
          empty={rows.length === 0}
          label={label}
        >
          {rows.map((row, index) => (
            <StagedRow
              focusOnMount={row.key === focusKey}
              key={row.key}
              list={list}
              listKey={listKey}
              name={name}
              number={index + 1}
              // Enter in the last row starts the next one.
              onEnter={() => {
                if (index === rows.length - 1) addRow();
              }}
              row={row}
              staged={staged}
              suffixes={suffixes}
            />
          ))}
        </IncomingRowsTable>
      )}
      {/* Below the rows, where the new one appears. */}
      {list && (
        <AddIncomingRowButton
          disabled={staged.disabled || staged.full}
          name={name}
          onClick={addRow}
        />
      )}
    </Box>
  );
};
