// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { DataQualityFilterControl } from './DataQualityFilterControl';

const access = vi.hoisted(() => ({ rules: true }));
vi.mock('../auth/useCan', () => ({ useCan: () => access.rules }));

const renderControl = (outdated = false) => {
  const onChange = vi.fn();
  const onOutdatedChange = vi.fn();
  render(
    <DataQualityFilterControl
      onChange={onChange}
      onOutdatedChange={onOutdatedChange}
      outdated={outdated}
      value={undefined}
    />,
  );
  return { onChange, onOutdatedChange };
};

beforeEach(() => {
  access.rules = true;
});

describe('DataQualityFilterControl', () => {
  it('filters to outdated records from the data quality menu', async () => {
    const user = userEvent.setup();
    const { onOutdatedChange } = renderControl();
    await user.click(screen.getByRole('button', { name: 'Data quality' }));
    expect(
      screen.getByRole('menuitem', { name: 'Open findings' }),
    ).toBeTruthy();
    await user.click(screen.getByRole('menuitem', { name: 'Outdated schema' }));
    expect(onOutdatedChange).toHaveBeenCalledWith(true);
  });

  it('offers only the outdated filter to viewers who cannot read rules', async () => {
    access.rules = false;
    const user = userEvent.setup();
    renderControl();
    await user.click(screen.getByRole('button', { name: 'Data quality' }));
    expect(
      screen.queryByRole('menuitem', { name: 'Open findings' }),
    ).toBeNull();
    expect(
      screen.getByRole('menuitem', { name: 'Outdated schema' }),
    ).toBeTruthy();
  });

  it('shows the applied outdated filter as a removable chip', async () => {
    access.rules = false;
    const { onOutdatedChange } = renderControl(true);
    expect(screen.queryByRole('button', { name: 'Data quality' })).toBeNull();
    await userEvent
      .setup()
      .click(
        screen.getByLabelText('Remove filter Data quality: Outdated schema'),
      );
    expect(onOutdatedChange).toHaveBeenCalledWith(false);
  });
});
