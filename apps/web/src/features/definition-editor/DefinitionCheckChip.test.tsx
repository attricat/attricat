// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { DefinitionCheckChip } from './DefinitionCheckChip';
import { checkStatuses } from './useDefinitionCheck';

const renderChip = (
  status: (typeof checkStatuses)[keyof typeof checkStatuses],
  errorLine?: number,
) => {
  const onShowError = vi.fn();
  const { container } = render(
    <DefinitionCheckChip
      check={{ stale: false, status }}
      errorLine={errorLine}
      onShowError={onShowError}
    />,
  );
  return { container, onShowError };
};

describe('DefinitionCheckChip', () => {
  it('shows nothing before a check runs', () => {
    expect(renderChip(checkStatuses.idle).container.textContent).toBe('');
  });

  it.each([
    [checkStatuses.checking, 'Checking…'],
    [checkStatuses.valid, 'Ready to save'],
    [checkStatuses.invalid, 'Cannot be saved'],
  ])('names the %s status without an action', (status, label) => {
    renderChip(status);
    expect(screen.getByText(label)).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('leads to the line of a located error', async () => {
    const { onShowError } = renderChip(checkStatuses.invalid, 4);
    await userEvent.click(
      screen.getByRole('button', { name: 'Problem on line 4' }),
    );
    expect(onShowError).toHaveBeenCalledTimes(1);
  });
});
