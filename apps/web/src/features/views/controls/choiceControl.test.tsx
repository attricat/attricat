// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ThemeProvider } from '@mui/material/styles';
import { makeTheme } from '../../../app/theme';
import { afterEach, describe, expect, it, vi } from 'vitest';
import i18n from '../../../i18n';
import type { Attribute } from '../../records/api';
import { ScalarAttributeEditor } from '../../records/components/ScalarAttributeEditor';
import {
  attributeFilterValueLabel,
  operatorsForAttribute,
} from '../../explorer/attributeFilters';
import { formatAttributeValue } from '../components/values/formatAttributeValue';

const size = {
  code: 'size',
  name: 'Size',
  value_type: 'string',
  value_schema: {
    enum: ['s', 'l'],
    type: 'string',
    'x-attricat-enum-labels': { s: 'Small' },
  },
} as Attribute;

afterEach(cleanup);

describe('enum choices', () => {
  it('edits a short list with labelled radio buttons', () => {
    const onChange = vi.fn();
    render(
      <ScalarAttributeEditor
        attribute={size}
        disabled={false}
        onChange={onChange}
        value=""
      />,
    );
    const group = screen.getByRole('radiogroup', { name: 'Size' });
    expect(
      within(group)
        .getAllByRole('radio')
        .map((radio) => radio.closest('label')?.textContent),
    ).toEqual(['Not set', 'Small', 'l']);
    fireEvent.click(screen.getByRole('radio', { name: 'Small' }));
    expect(onChange).toHaveBeenCalledWith('s');
  });

  it('colors options without changing their submitted or filtered code', () => {
    const attribute = {
      ...size,
      value_schema: {
        type: 'string',
        enum: ['s', 'l'],
        'x-attricat-enum-options': [
          { code: 's', label: 'Small', color: 'pink' },
        ],
      },
    } as Attribute;
    const onChange = vi.fn();
    render(
      <ScalarAttributeEditor
        attribute={attribute}
        disabled={false}
        onChange={onChange}
        value=""
      />,
    );
    expect(screen.getByText('Small').closest('.MuiChip-root')).toBeTruthy();
    expect(screen.getByText('l').closest('.MuiChip-root')).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'Small' }));
    expect(onChange).toHaveBeenCalledWith('s');
    expect(
      attributeFilterValueLabel(
        i18n.t,
        { field: 'size', operator: 'eq', value: 's' },
        attribute,
      ),
    ).toBe('Small');
  });

  it('offers no way back to unset when a value is required', () => {
    render(
      <ScalarAttributeEditor
        attribute={size}
        disabled={false}
        onChange={vi.fn()}
        required
        value="s"
      />,
    );
    expect(screen.queryByRole('radio', { name: 'Not set' })).toBeNull();
  });

  it('searches a long list of choices', async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const country = {
      code: 'country',
      name: 'Country',
      value_type: 'string',
      value_schema: {
        type: 'string',
        enum: ['pl', 'de', 'fr', 'es', 'it', 'nl'],
        'x-attricat-enum-options': [
          { code: 'pl', label: 'Poland', color: 'pink' },
          { code: 'nl', label: 'Netherlands', color: 'orange' },
        ],
      },
    } as Attribute;
    render(
      <ThemeProvider theme={makeTheme('light')}>
        <ScalarAttributeEditor
          attribute={country}
          disabled={false}
          onChange={onChange}
          value="pl"
        />
      </ThemeProvider>,
    );
    const input = screen.getByRole('combobox', { name: 'Country' });
    expect(input).toHaveProperty('value', 'Poland');
    await user.clear(input);
    expect(onChange).not.toHaveBeenCalled();
    await user.type(input, 'nether');
    const option = screen.getByRole('option', { name: 'Netherlands' });
    expect(option.querySelector('.MuiChip-root')).toBeTruthy();
    await user.click(option);
    expect(onChange).toHaveBeenCalledWith('nl');
  });

  it('keeps a value that is no longer allowed visible', () => {
    render(
      <ScalarAttributeEditor
        attribute={size}
        disabled={false}
        onChange={vi.fn()}
        value="xl"
      />,
    );
    expect(screen.getByText('Not an allowed value: xl')).toBeTruthy();
  });

  it('shows labels and filters by exact value', () => {
    expect(formatAttributeValue(size, 's')).toBe('Small');
    expect(formatAttributeValue(size, 'l')).toBe('l');
    expect(operatorsForAttribute(size)).toEqual(['eq', 'is_set']);
    expect(
      attributeFilterValueLabel(
        i18n.t,
        { field: 'size', operator: 'eq', value: 's' },
        size,
      ),
    ).toBe('Small');
  });
});
