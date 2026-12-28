// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import type { ViewDefinition } from '../../records/api';
import { RecordView } from './RecordView';

vi.mock('./IncomingRelationshipListDisplay', async (importOriginal) => ({
  ...(await importOriginal()),
  IncomingRelationshipListDisplay: ({
    node,
  }: {
    node: { label: string; editable?: boolean };
  }) => (
    <p>
      {node.label}: {node.editable ? 'editable' : 'read-only'}
    </p>
  ),
}));

const recordId = '0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9d';

const view = {
  type: 'incoming_relationship_list',
  label: 'Lines',
  page_size: 50,
  relationships: [{ source_blueprint: 'order_line', field: 'order' }],
  display: 'table',
  editable: true,
} as unknown as ViewDefinition;

describe('RecordView', () => {
  it('keeps the editability a list of linking records declares', () => {
    render(
      <RecordView
        attributes={[]}
        recordId={recordId}
        values={{}}
        view={view}
      />,
    );

    expect(screen.getByText('Lines: editable')).toBeTruthy();
  });

  it('shows lists of linking records read-only in a read-only view', () => {
    render(
      <RecordView
        attributes={[]}
        readOnly
        recordId={recordId}
        values={{}}
        view={view}
      />,
    );

    expect(screen.getByText('Lines: read-only')).toBeTruthy();
  });

  it('leaves lists of linking records out of a record not saved yet', () => {
    const { container } = render(
      <RecordView
        attributes={[]}
        values={{}}
        view={
          {
            ...(view as object),
            display: 'list',
            editable: false,
          } as unknown as ViewDefinition
        }
      />,
    );

    expect(container.textContent).toBe('');
  });
});

describe('RecordView layouts', () => {
  it('leaves out an accordion section and a grid with nothing to show', () => {
    render(
      <RecordView
        attributes={[{ code: 'title', name: 'Title', value_type: 'string' }]}
        values={{}}
        view={
          {
            type: 'stack',
            children: [
              { type: 'field', field: 'title' },
              {
                type: 'accordion',
                sections: [
                  {
                    label: 'Invoice',
                    // Fields this form leaves out, such as read-only ones.
                    children: [
                      {
                        type: 'grid',
                        columns: 2,
                        children: [{ type: 'field', field: 'invoice_number' }],
                      },
                    ],
                  },
                  {
                    label: 'Notes',
                    children: [{ type: 'field', field: 'title' }],
                  },
                ],
              },
            ],
          } as unknown as ViewDefinition
        }
      />,
    );

    expect(screen.queryByText('Invoice')).toBeNull();
    expect(screen.getByText('Notes')).toBeTruthy();
  });

  it('shows accordion sections that share a label', () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <RecordView
        attributes={[{ code: 'title', name: 'Title', value_type: 'string' }]}
        values={{}}
        view={
          {
            type: 'accordion',
            sections: ['Notes', 'Notes'].map((label) => ({
              label,
              children: [{ type: 'field', field: 'title' }],
            })),
          } as unknown as ViewDefinition
        }
      />,
    );
    expect(screen.getAllByText('Notes')).toHaveLength(2);
    // React warns about sections that share a key, and can keep stale ones.
    expect(reported).not.toHaveBeenCalled();
    reported.mockRestore();
  });
});

describe('RecordView suffixes', () => {
  it("shows each field's first suffix path with a value", () => {
    render(
      <RecordView
        attributes={[
          { code: 'quantity', name: 'Quantity', value_type: 'number' },
          {
            code: 'base_quantity',
            name: 'Base quantity',
            value_type: 'number',
          },
        ]}
        suffixValues={{ 'item.base_unit.code': 'pcs' }}
        values={{ quantity: { value: 2 }, base_quantity: { value: 100 } }}
        view={{
          type: 'stack',
          children: [
            {
              type: 'field',
              field: 'quantity',
              suffix: ['conversion.unit.code', 'item.base_unit.code'],
            },
            { type: 'field', field: 'base_quantity' },
          ],
        }}
      />,
    );

    // Only the field that lists a suffix shows one.
    expect(screen.getAllByText('pcs')).toHaveLength(1);
    expect(screen.getByText('2').parentElement?.textContent).toBe('2pcs');
  });
});
