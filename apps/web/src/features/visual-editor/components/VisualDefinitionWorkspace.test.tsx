// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, expect, it, vi } from 'vitest';
import '../../../i18n';
import { checkStatuses } from '../../definition-editor/useDefinitionCheck';
import { CommitTextField } from './CommitTextField';
import { VisualDefinitionWorkspace } from './VisualDefinitionWorkspace';

afterEach(cleanup);

/** Saves the definition it rendered with, as the editor pages do. */
const Editor = ({ save }: { save: (definition: string) => void }) => {
  const [definition, setDefinition] = useState('old');
  return (
    <VisualDefinitionWorkspace
      check={{ stale: false, status: checkStatuses.valid }}
      onSave={() => save(definition)}
      onShowYaml={vi.fn()}
      preview={null}
      toolbar={null}
    >
      <CommitTextField
        label="Code"
        onCommit={setDefinition}
        value={definition}
      />
    </VisualDefinitionWorkspace>
  );
};

it('saves what is still being typed on Ctrl+S', async () => {
  const user = userEvent.setup();
  const save = vi.fn();
  render(<Editor save={save} />);
  const field = screen.getByRole('textbox', { name: 'Code' });
  await user.clear(field);
  await user.type(field, 'new');
  await user.keyboard('{Control>}s{/Control}');
  expect(save).toHaveBeenCalledExactlyOnceWith('new');
});
