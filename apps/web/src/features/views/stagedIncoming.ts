import { createContext } from 'react';
import { z } from 'zod';
import { randomUuid } from '../../components/randomUuid';
import type { Attribute, BlueprintWithAttributes } from '../records/api';
import type { IncomingRowModel } from './components/incomingRowModel';

/** One record entered in an incoming relationship table before it exists. */
export type StagedIncomingRow = {
  /** Identifies the row while it is edited; never sent. */
  key: string;
  /** Values by attribute code, without the link to the record being created. */
  fields: Readonly<Record<string, string>>;
};

/** Staged rows by {@link stagedIncomingListKey}. */
export type StagedIncomingRows = Readonly<
  Record<string, readonly StagedIncomingRow[]>
>;

/** Why a staged row cannot be created, shown on the row. */
export type StagedRowProblem = {
  fieldErrors: Readonly<Record<string, string>>;
  formError?: string;
  /** The save failure of this row's own create. */
  error?: Error;
};

/** A table of staged rows, whose source blueprint has loaded. */
export type StagedIncomingList = {
  blueprint: BlueprintWithAttributes;
  columns: readonly Attribute[];
  /** The relationship linking each row to the record being created. */
  field: string;
  model: IncomingRowModel;
};

/**
 * Records linking to a record that is still being created, such as an order's
 * lines entered on the new order's form. They are created together with it.
 */
export type StagedIncoming = {
  /** The ID the record being created will be given, which rows link to. */
  parentId: string;
  /** The context the rows' values are written in. */
  contextId: string | null;
  rows: StagedIncomingRows;
  updateRows: (
    listKey: string,
    update: (
      rows: readonly StagedIncomingRow[],
    ) => readonly StagedIncomingRow[],
  ) => void;
  /** By row key. */
  problems: Readonly<Record<string, StagedRowProblem>>;
  /** Forgets a row's problems once it is edited. */
  clearProblem: (rowKey: string, attributeCode: string) => void;
  /** By list key; a list is missing until its source blueprint loads. */
  lists: ReadonlyMap<string, StagedIncomingList>;
  /** No more rows fit in one save. */
  full: boolean;
  disabled: boolean;
};

export const StagedIncomingContext = createContext<StagedIncoming | undefined>(
  undefined,
);

export const stagedIncomingListKey = (relationship: {
  source_blueprint: string;
  field: string;
}) => `${relationship.source_blueprint}.${relationship.field}`;

/** Staged rows as kept in the create form's draft. */
export const stagedIncomingDraftSchema = z.record(
  z.string(),
  z.array(z.record(z.string(), z.string())),
);
export type StagedIncomingDraft = z.infer<typeof stagedIncomingDraftSchema>;

export const stagedRowsDraft = (rows: StagedIncomingRows) =>
  Object.fromEntries(
    Object.entries(rows).flatMap(([listKey, list]) =>
      list.length > 0
        ? [[listKey, list.map((row) => ({ ...row.fields }))]]
        : [],
    ),
  ) satisfies StagedIncomingDraft;

export const newStagedRow = (
  fields: Readonly<Record<string, string>> = {},
): StagedIncomingRow => ({ key: randomUuid(), fields });
