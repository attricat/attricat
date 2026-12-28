// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { namedViews } from '../../views/schemas';
import { blueprintEditorTabs } from '../editorPlace';
import { BlueprintVisualEditor } from './BlueprintVisualEditor';

afterEach(cleanup);

const Editor = ({
  initial,
  onDefinition,
  open = [],
}: {
  initial: string;
  onDefinition?: (definition: string) => void;
  open?: string[];
}) => {
  const [definition, setDefinition] = useState(initial);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set(open));
  return (
    <QueryClientProvider client={new QueryClient()}>
      <BlueprintVisualEditor
        creating
        definition={definition}
        expanded={expanded}
        onChange={(next) => {
          setDefinition(next);
          onDefinition?.(next);
        }}
        onExpandedChange={setExpanded}
        onFocusBlock={vi.fn()}
        onShowYaml={vi.fn()}
        onTabChange={vi.fn()}
        onViewChange={vi.fn()}
        readOnly={false}
        tab={blueprintEditorTabs.attributes}
        view={namedViews.detail}
      />
    </QueryClientProvider>
  );
};

const definitionOf = (attributes: string) =>
  `code: vehicle\nname: Vehicle\nkind: record\nattributes:\n${attributes}`;

describe('BlueprintVisualEditor', () => {
  it('stays on the attribute whose code changes', async () => {
    const user = userEvent.setup();
    render(
      <Editor
        initial={definitionOf('  - code: seats\n    value_type: string\n')}
        open={['seats']}
      />,
    );
    const row = document.querySelector('[data-attribute-code]');
    const code = screen.getByDisplayValue('seats');
    await user.clear(code);
    await user.type(code, 'seat_count{Enter}');
    expect(row?.getAttribute('data-attribute-code')).toBe('seat_count');
    expect(row?.isConnected).toBe(true);
    expect(document.activeElement).toBe(code);
  });

  it('moves the attribute it shows past an entry it cannot', async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    render(
      <Editor
        initial={definitionOf(
          '  -\n  - code: seats\n    value_type: string\n  - code: doors\n    value_type: string\n',
        )}
        onDefinition={changed}
      />,
    );
    const actions = screen.getAllByRole('button', { name: /^Actions for/ });
    await user.click(actions[0]);
    expect(
      screen
        .getByRole('menuitem', { name: 'Move up' })
        .getAttribute('aria-disabled'),
    ).toBe('true');
    await user.click(screen.getByRole('menuitem', { name: 'Move down' }));
    const next: string = changed.mock.lastCall?.[0];
    expect(next.indexOf('doors')).toBeLessThan(next.indexOf('seats'));
  });
});
