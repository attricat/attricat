// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../../i18n';
import { RecordFieldRow } from './RecordFieldRow';

const attribute = {
  code: 'website',
  name: 'Website',
  value_type: 'string' as const,
};

describe('RecordFieldRow', () => {
  it('leaves an editor to name the field, so it is announced once', () => {
    render(
      <RecordFieldRow attribute={attribute} required>
        <input aria-label="Website" />
      </RecordFieldRow>,
    );

    const label = screen.getByText('Website', { selector: 'p' });
    expect(label.getAttribute('aria-hidden')).toBe('true');
    expect(label.textContent).toBe('Website *');
    expect(screen.getByRole('textbox', { name: 'Website' })).toBeTruthy();
  });

  it('names a read-only field with its label', () => {
    render(
      <RecordFieldRow attribute={attribute} readOnly>
        <span>example.com</span>
      </RecordFieldRow>,
    );

    expect(screen.getByText('Website').getAttribute('aria-hidden')).toBeNull();
  });

  it('marks a changed row and an empty value for their styles', () => {
    const { container } = render(
      <RecordFieldRow attribute={attribute} changed empty quiet>
        <input aria-label="Website" />
      </RecordFieldRow>,
    );

    expect(container.querySelector('[data-changed]')).toBeTruthy();
    expect(container.querySelector('[data-empty]')).toBeTruthy();
  });

  it('shows the field’s type icon before its label', () => {
    const { container } = render(
      <RecordFieldRow attribute={attribute} readOnly>
        <span>example.com</span>
      </RecordFieldRow>,
    );

    expect(
      container.querySelector('[data-field-label] .lucide-type'),
    ).toBeTruthy();
  });
});
