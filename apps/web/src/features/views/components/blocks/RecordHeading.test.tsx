// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { tagColorSwatches } from '../../../../app/tagColors';
import { hexToRgb } from '../../../tag-colors/testColors';
import { makeTheme } from '../../../../app/theme';
import '../../../../i18n';
import { STATUS_SCHEMA_KEY } from '../../../records/status';
import type { Attribute, ViewDefinition } from '../../../records/api';
import { RecordHeading } from './RecordHeading';

const attributes = [
  { code: 'title', value_type: 'string', context_fallback: 'default' },
] satisfies Attribute[];

const view = {
  type: 'stack',
  component: { id: 'attricat.record_heading', version: 1, props: {} },
  children: [
    { type: 'field', field: 'title' },
    { type: 'text', text: 'Generated catalog product' },
  ],
} satisfies ViewDefinition;

afterEach(cleanup);

describe('RecordHeading', () => {
  it('renders a configured field heading', () => {
    render(
      <RecordHeading
        attributes={attributes}
        recordId="record-1"
        values={{ title: { value: 'Product 001' } }}
        view={view}
      />,
    );
    expect(screen.getByText('Product 001')).toBeTruthy();
    expect(screen.getByText('Generated catalog product')).toBeTruthy();
  });

  it("leads the title with the blueprint's tile", () => {
    render(
      <ThemeProvider theme={makeTheme('light')}>
        <RecordHeading
          attributes={attributes}
          blueprint={{ code: 'sales_order', name: 'Sales orders' }}
          recordId="record-1"
          values={{ title: { value: 'Product 001' } }}
          view={view}
        />
      </ThemeProvider>,
    );
    expect(
      screen.getByRole('heading', { name: 'Product 001' }).textContent,
    ).toBe('SOProduct 001');
  });

  it('uses the explicit tile color and the choice color independently', () => {
    const size = {
      code: 'size',
      value_type: 'string',
      value_schema: {
        enum: ['s'],
        'x-attricat-enum-options': [
          { code: 's', label: 'Small', color: 'purple' },
        ],
      },
    } satisfies Attribute;
    render(
      <ThemeProvider theme={makeTheme('dark')}>
        <RecordHeading
          attributes={[...attributes, size]}
          blueprint={{
            code: 'sales_order',
            name: 'Sales orders',
            color: 'pink',
          }}
          recordId="record-1"
          values={{ title: { value: 'Order' }, size: { value: 's' } }}
          view={{
            ...view,
            children: [...view.children, { type: 'field', field: 'size' }],
          }}
        />
      </ThemeProvider>,
    );
    expect(getComputedStyle(screen.getByText('SO')).backgroundColor).toBe(
      hexToRgb(tagColorSwatches.dark.pink.background),
    );
    expect(
      getComputedStyle(screen.getByText('Small').closest('.MuiChip-root')!)
        .backgroundColor,
    ).toBe(hexToRgb(tagColorSwatches.dark.purple.background));
  });

  it('renders a status field as its chip', () => {
    const status = {
      code: 'state',
      value_type: 'string',
      context_fallback: 'default',
      value_schema: {
        [STATUS_SCHEMA_KEY]: {
          version: 1,
          options: [{ code: 'live', label: 'Live', tone: 'success' }],
        },
      },
    } satisfies Attribute;
    const { container } = render(
      <RecordHeading
        attributes={[...attributes, status]}
        recordId="record-1"
        values={{ title: { value: 'Product 001' }, state: { value: 'live' } }}
        view={{
          ...view,
          children: [...view.children, { type: 'field', field: 'state' }],
        }}
      />,
    );
    expect(screen.getByText('Live')).toBeTruthy();
    expect(container.querySelector('.MuiChip-colorSuccess')).toBeTruthy();
  });
});
