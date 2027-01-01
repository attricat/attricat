// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import '../../../i18n';
import { CommitTextField } from './CommitTextField';

afterEach(cleanup);

it('leaves the keys of an input method to it', async () => {
  const commit = vi.fn();
  render(<CommitTextField label="Label" onCommit={commit} value="" />);
  const field = screen.getByRole<HTMLInputElement>('textbox', {
    name: 'Label',
  });
  await userEvent.type(field, '見出し');
  fireEvent.keyDown(field, { isComposing: true, key: 'Enter' });
  fireEvent.keyDown(field, { isComposing: true, key: 'Escape' });
  // Safari has already ended the composition.
  fireEvent.keyDown(field, { key: 'Enter', keyCode: 229 });
  expect(commit).not.toHaveBeenCalled();
  expect(field.value).toBe('見出し');
  fireEvent.keyDown(field, { key: 'Enter', keyCode: 13 });
  expect(commit).toHaveBeenCalledExactlyOnceWith('見出し');
});
