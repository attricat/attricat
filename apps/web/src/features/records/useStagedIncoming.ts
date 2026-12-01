import { useQueries } from '@tanstack/react-query';
import { useCallback, useMemo, useState } from 'react';
import { ApiRequestError } from '../../api/request';
import { randomUuid } from '../../components/randomUuid';
import { incomingRowModel } from '../views/components/incomingRowModel';
import { incomingTableColumns } from '../views/components/incomingTableColumns';
import {
  incomingDisplays,
  viewBlockTypes,
  type IncomingRelationshipListNode,
} from '../views/schemas';
import {
  newStagedRow,
  stagedIncomingListKey,
  stagedRowsDraft,
  type StagedIncoming,
  type StagedIncomingDraft,
  type StagedIncomingList,
  type StagedIncomingRow,
  type StagedIncomingRows,
  type StagedRowProblem,
} from '../views/stagedIncoming';
import { viewNodes } from '../views/viewFieldComponents';
import { ownedRecordsNode } from '../views/ownedRecords';
import { isLayoutView } from '../views/layoutView';
import type {
  Attribute,
  BlueprintWithAttributes,
  RecordBatchCreate,
  ViewDefinition,
} from './api';
import {
  MAX_RECORD_BATCH_OPERATIONS,
  recordBatchOperations,
} from './constants';
import { blueprintByCodeOptions } from './queryOptions';
import { recordBatchErrorDetailsSchema } from './schemas';

/**
 * The tables of the view that records can be entered in: its editable
 * incoming tables and the tables of its `owned_records` fields, every one of
 * them when the blueprint lays out no detail view.
 */
export const stagedIncomingNodes = (
  view: ViewDefinition | undefined,
  attributes: readonly Attribute[] = [],
): IncomingRelationshipListNode[] => {
  const byCode = new Map(
    attributes.map((attribute) => [attribute.code, attribute]),
  );
  const owned = (code: string) => {
    const attribute = byCode.get(code);
    return attribute && ownedRecordsNode(attribute);
  };
  if (!isLayoutView(view))
    return attributes
      .map(ownedRecordsNode)
      .filter((node): node is IncomingRelationshipListNode => Boolean(node));
  return viewNodes(view).flatMap((node): IncomingRelationshipListNode[] => {
    if (node.type === viewBlockTypes.field) {
      const table = owned(node.field);
      return table ? [table] : [];
    }
    return node.type === viewBlockTypes.incomingRelationshipList &&
      node.display === incomingDisplays.table &&
      Boolean(node.editable) &&
      node.relationships.length > 0
      ? [node]
      : [];
  });
};

const noRows: readonly StagedIncomingRow[] = [];
const noProblems: Readonly<Record<string, StagedRowProblem>> = {};

/**
 * The batch operation a failed save names when it is one of the related
 * records' creates, after the new record's own; `undefined` otherwise.
 */
export const failedRelatedOperation = (error: unknown) => {
  if (!(error instanceof ApiRequestError)) return undefined;
  const details = recordBatchErrorDetailsSchema.safeParse(error.details);
  return details.success && details.data.operation_index > 0
    ? details.data.operation_index
    : undefined;
};

const hasProblem = (problem: StagedRowProblem) =>
  Object.keys(problem.fieldErrors).length > 0 || Boolean(problem.formError);

/** A staged row without a value in any of its cells is skipped. */
const isEmptyRow = (list: StagedIncomingList, row: StagedIncomingRow) =>
  [...list.model.cells.keys()].every((code) => !row.fields[code]?.trim());

/**
 * Records entered in a new record's incoming tables, such as a new order's
 * lines, created in one batch with it. The new record's ID is chosen here so
 * each row can link to it.
 */
export const useStagedIncoming = ({
  blueprint,
  contextId,
  disabled,
  error,
}: {
  blueprint?: BlueprintWithAttributes;
  contextId: string | null;
  disabled: boolean;
  /** The last save's failure. */
  error: Error | null;
}) => {
  const [parentId, setParentId] = useState(() => randomUuid());
  const [rows, setRows] = useState<StagedIncomingRows>({});
  const [problems, setProblems] = useState(noProblems);
  // The staged rows' keys in the order of the last save's creates, after the
  // new record's own.
  const [submittedKeys, setSubmittedKeys] = useState<readonly string[]>([]);
  const nodes = stagedIncomingNodes(
    blueprint?.blueprint.views.detail,
    blueprint?.attributes,
  );
  const sources = useQueries({
    queries: nodes.map((node) =>
      blueprintByCodeOptions(node.relationships[0].source_blueprint),
    ),
  });
  // A failed save names the batch operation; after the new record's own,
  // they are the staged rows in the order they were sent.
  const failedOperation = failedRelatedOperation(error);
  const failedRowKey =
    failedOperation === undefined
      ? undefined
      : submittedKeys[failedOperation - 1];
  const lists = new Map<string, StagedIncomingList>();
  nodes.forEach((node, index) => {
    const source = sources[index].data;
    const { field } = node.relationships[0];
    if (!source) return;
    const columns = incomingTableColumns(source, node, field);
    lists.set(stagedIncomingListKey(node.relationships[0]), {
      blueprint: source,
      columns,
      field,
      model: incomingRowModel({ blueprint: source, columns, contextId, field }),
    });
  });
  const count = Object.values(rows).reduce(
    (total, list) => total + list.length,
    0,
  );
  const updateRows = useCallback<StagedIncoming['updateRows']>(
    (listKey, update) =>
      setRows((current) => ({
        ...current,
        [listKey]: update(current[listKey] ?? noRows),
      })),
    [],
  );
  const clearProblem = useCallback((rowKey: string, attributeCode: string) => {
    setProblems((current) => {
      const problem = current[rowKey];
      if (!problem) return current;
      const fieldErrors = { ...problem.fieldErrors };
      delete fieldErrors[attributeCode];
      return { ...current, [rowKey]: { fieldErrors } };
    });
  }, []);
  const value: StagedIncoming = {
    clearProblem,
    contextId,
    disabled,
    // The new record takes one of the batch's operations.
    full: count + 1 >= MAX_RECORD_BATCH_OPERATIONS,
    lists,
    parentId,
    problems:
      failedRowKey && error
        ? {
            ...problems,
            [failedRowKey]: {
              ...problems[failedRowKey],
              fieldErrors: problems[failedRowKey]?.fieldErrors ?? {},
              error,
            },
          }
        : problems,
    rows,
    updateRows,
  };
  const draft = useMemo(() => stagedRowsDraft(rows), [rows]);

  /**
   * Checks every staged row and returns their creates, or the first row that
   * needs attention; the problems are then shown on the rows. Throws when a
   * table with rows could not load its blueprint.
   */
  const creates = ():
    { operations: RecordBatchCreate[] } | { invalidRowKey: string } => {
    const next: Record<string, StagedRowProblem> = {};
    const operations: RecordBatchCreate[] = [];
    const keys: string[] = [];
    for (const [listKey, listRows] of Object.entries(rows)) {
      if (listRows.length === 0) continue;
      const list = lists.get(listKey);
      if (!list) throw new Error(`the blueprint of ${listKey} has not loaded`);
      for (const row of listRows) {
        if (isEmptyRow(list, row)) continue;
        const values = { ...row.fields, [list.field]: parentId };
        const validation = list.model.validate(values, { linkUnsaved: true });
        if (hasProblem(validation)) {
          next[row.key] = validation;
          continue;
        }
        operations.push({
          op: recordBatchOperations.create,
          blueprint: {
            code: list.blueprint.blueprint.code,
            version: list.blueprint.blueprint.version,
          },
          // Suggested values of fields without a column are kept in the row.
          values: list.model.recordValues(
            values,
            (code) => row.fields[code] !== undefined,
          ),
        });
        keys.push(row.key);
      }
    }
    setProblems(next);
    const [invalidRowKey] = Object.keys(next);
    if (invalidRowKey) return { invalidRowKey };
    setSubmittedKeys(keys);
    return { operations };
  };

  /** Starts over for the next record, with a new ID. */
  const reset = () => {
    setParentId(randomUuid());
    setRows({});
    setProblems(noProblems);
    setSubmittedKeys([]);
  };

  const restore = useCallback(
    (restored: StagedIncomingDraft) =>
      setRows(
        Object.fromEntries(
          Object.entries(restored).map(([listKey, list]) => [
            listKey,
            list.map((fields) => newStagedRow(fields)),
          ]),
        ),
      ),
    [],
  );

  return {
    count,
    creates,
    draft,
    failedRowKey,
    parentId,
    reset,
    restore,
    value,
  };
};
