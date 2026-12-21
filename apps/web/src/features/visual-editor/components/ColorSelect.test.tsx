// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material/styles';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { makeTheme } from '../../../app/theme';
import '../../../i18n';
import { ColorSelect } from './ColorSelect';

afterEach(cleanup);
it.each(['light', 'dark'] as const)(
  'selects and resets a named option color in %s mode',
  async (mode) => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(
      <ThemeProvider theme={makeTheme(mode)}>
        <ColorSelect
          option="Small"
          value="teal"
          disabled={false}
          onChange={onChange}
        />
      </ThemeProvider>,
    );
    const select = screen.getByRole('combobox', { name: /Small/ });
    await user.click(select);
    await user.click(screen.getByRole('option', { name: 'Purple' }));
    expect(onChange).toHaveBeenLastCalledWith('purple');
    await user.click(select);
    await user.click(screen.getByRole('option', { name: 'Default' }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  },
);
