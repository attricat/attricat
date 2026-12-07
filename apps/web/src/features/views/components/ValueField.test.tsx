// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material/styles';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { makeTheme } from '../../../app/theme';
import '../../../i18n';
import { FieldDiagnosticsContext } from '../../records/fieldDiagnostics';
import { FieldLocksContext } from '../../records/fieldLocks';
import type { Finding } from '../../rules/schemas';
import { ScalarAttributeEditor } from '../../records/components/ScalarAttributeEditor';
import { ValueSuffixContext } from '../suffixes';
import { ValueField } from './ValueField';

const theme = makeTheme('light');
const polishContextId = crypto.randomUUID();
const finding: Finding = {
  id: crypto.randomUUID(),
  rule_id: crypto.randomUUID(),
  rule_version: 1,
  record_id: crypto.randomUUID(),
  context_id: polishContextId,
  severity: 'error',
  message: "'title' is required",
  evidence: { attribute_code: 'title' },
  state: 'open',
  acknowledged_at: null,
  resolved_at: null,
  created_at: '2026-10-20T13:54:17Z',
  updated_at: '2026-10-20T13:54:17Z',
};

const renderField = (code: string) =>
  render(
    <ThemeProvider theme={theme}>
      <FieldDiagnosticsContext
        value={{
          contextCode: 'cars_pl',
          contextId: polishContextId,
          findings: [finding],
        }}
      >
        <ValueField
          attribute={{ code, name: code, value_type: 'string' }}
          resolved={{ value: 'Passat' }}
        />
      </FieldDiagnosticsContext>
    </ThemeProvider>,
  );

// The browser's own spelling of a CSS color, to compare computed styles.
const cssColor = (color: string) => {
  const element = document.createElement('div');
  element.style.backgroundColor = color;
  return element.style.backgroundColor;
};

// The label sits in the field's own stack, which carries the tint.
const fieldOf = (label: string) =>
  screen.getByText(label).closest<HTMLElement>('.MuiStack-root')!;

describe('ValueField', () => {
  it('marks a locked field beside its label, with the reason', async () => {
    render(
      <ThemeProvider theme={theme}>
        <FieldLocksContext
          value={
            new Map([
              [
                'quantity',
                'Posted, so it can’t change. Correct it with a separate document.',
              ],
            ])
          }
        >
          <ValueField
            attribute={{
              code: 'quantity',
              name: 'Quantity',
              value_type: 'number',
            }}
            resolved={{ value: 120 }}
          />
          <ValueField
            attribute={{ code: 'note', name: 'Note', value_type: 'string' }}
            resolved={{ value: 'Dock 2' }}
          />
        </FieldLocksContext>
      </ThemeProvider>,
    );
    const lock = screen.getByRole('img', {
      name: 'Posted, so it can’t change. Correct it with a separate document.',
    });
    expect(screen.getAllByRole('img')).toHaveLength(1);
    // Keyboard users reach the reason as well.
    await userEvent.tab();
    expect(document.activeElement).toBe(lock);
    expect((await screen.findByRole('tooltip')).textContent).toBe(
      'Posted, so it can’t change. Correct it with a separate document.',
    );
    expect(fieldOf('Quantity').contains(lock)).toBe(true);
  });

  it('tints a field with data quality findings', () => {
    renderField('title');

    expect(getComputedStyle(fieldOf('title')).backgroundColor).toBe(
      cssColor(theme.palette.error.tint!),
    );
  });

  it('leaves a field without findings unmarked', () => {
    renderField('description');

    expect(getComputedStyle(fieldOf('description')).backgroundColor).not.toBe(
      cssColor(theme.palette.error.tint!),
    );
  });
});

describe('ValueField suffix', () => {
  const quantity = {
    code: 'quantity',
    name: 'Quantity',
    value_type: 'number' as const,
  };

  it('shows the unit after a number on the detail page', () => {
    render(
      <ThemeProvider theme={theme}>
        <ValueField attribute={quantity} resolved={{ value: 12 }} suffix="kg" />
      </ThemeProvider>,
    );
    expect(screen.getByText('12')).toBeTruthy();
    expect(screen.getByText('kg')).toBeTruthy();
  });

  it('leaves the unit out while the number is empty', () => {
    render(
      <ThemeProvider theme={theme}>
        <ValueField
          attribute={quantity}
          resolved={{ value: null }}
          suffix="kg"
        />
      </ThemeProvider>,
    );
    expect(screen.queryByText('kg')).toBeNull();
  });

  it('puts the unit at the end of the number input while editing', () => {
    render(
      <ThemeProvider theme={theme}>
        <ValueField
          attribute={quantity}
          renderEditor={(attribute) => (
            <ScalarAttributeEditor
              attribute={attribute}
              disabled={false}
              onChange={() => undefined}
              value="12"
            />
          )}
          suffix="box"
        />
      </ThemeProvider>,
    );
    const input = screen.getByRole('spinbutton', { name: 'Quantity' });
    expect(
      input
        .closest('.MuiInputBase-root')
        ?.querySelector('.MuiInputAdornment-root')?.textContent,
    ).toBe('box');
  });

  it('gives a text input no unit', () => {
    render(
      <ThemeProvider theme={theme}>
        <ValueSuffixContext value="box">
          <ScalarAttributeEditor
            attribute={{ code: 'note', name: 'Note', value_type: 'string' }}
            disabled={false}
            onChange={() => undefined}
            value="hello"
          />
        </ValueSuffixContext>
      </ThemeProvider>,
    );
    expect(screen.queryByText('box')).toBeNull();
  });
});
