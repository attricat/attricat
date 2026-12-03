// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import '../i18n';
import { IssuedSecretDialog } from './IssuedSecretDialog';

const copy = vi.hoisted(() => vi.fn());
vi.mock('./useCopyToClipboard', () => ({ useCopyToClipboard: () => copy }));

it('copies the value and closes only with its button', async () => {
  const onClose = vi.fn();
  render(
    <IssuedSecretDialog
      copyLabel="Copy it"
      maxWidth="xs"
      onClose={onClose}
      title="New secret"
      value="s3cret"
      warning="Shown once"
    />,
  );
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Copy it' }));
  expect(copy).toHaveBeenCalledWith('s3cret');
  await user.keyboard('{Escape}');
  expect(onClose).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Close' }));
  expect(onClose).toHaveBeenCalledOnce();
});
