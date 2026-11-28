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
});
