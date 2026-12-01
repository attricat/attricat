import { describe, expect, it } from 'vitest';
import type { Attribute, ViewDefinition } from '../records/api';
import { stagedIncomingNodes } from '../records/useStagedIncoming';
import { OWNED_RECORDS_PAGE_SIZE, ownedRecordsNode } from './ownedRecords';
import { incomingDisplays, viewBlockTypes } from './schemas';

const lines = {
  code: 'lines',
  name: 'Lines',
  value_type: 'owned_records',
  owned_blueprint_code: 'order_line',
  back_link: 'order',
} as Attribute;
const title = { code: 'title', value_type: 'string' } as Attribute;

const linesTable = {
  type: viewBlockTypes.incomingRelationshipList,
  label: 'Lines',
  relationships: [{ source_blueprint: 'order_line', field: 'order' }],
  page_size: OWNED_RECORDS_PAGE_SIZE,
  display: incomingDisplays.table,
  editable: true,
};

describe('ownedRecordsNode', () => {
  it('shows an owned_records attribute as an editable table of its records', () => {
    expect(ownedRecordsNode(lines)).toEqual(linesTable);
  });

  it('leaves other attributes alone', () => {
    expect(ownedRecordsNode(title)).toBeUndefined();
  });
});

describe('stagedIncomingNodes', () => {
  it("enters records in the tables of a view's owned_records fields", () => {
    const view = {
      type: viewBlockTypes.stack,
      children: [
        { type: viewBlockTypes.field, field: 'title' },
        { type: viewBlockTypes.field, field: 'lines' },
      ],
    } as ViewDefinition;
    expect(stagedIncomingNodes(view, [title, lines])).toEqual([linesTable]);
  });

  it('enters records in every owned_records table without a detail view', () => {
    expect(stagedIncomingNodes(undefined, [title, lines])).toEqual([
      linesTable,
    ]);
  });
});
