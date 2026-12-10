// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { FieldValueAtRest } from './FieldValueAtRest';

const attribute = { code: 'care_notes', value_type: 'string' as const };

describe('FieldValueAtRest', () => {
  it('opens the editor from a click on the value or its edit button', async () => {
    const user = userEvent.setup();
    const onEdit = vi.fn();
    render(
      <FieldValueAtRest attribute={attribute} onEdit={onEdit}>
        <p>Wipe dry</p>
      </FieldValueAtRest>,
    );

    await user.click(screen.getByText('Wipe dry'));
    expect(onEdit).toHaveBeenCalledOnce();
    await user.click(screen.getByRole('button', { name: 'Edit care notes' }));
    expect(onEdit).toHaveBeenCalledTimes(2);
  });

  it('leaves a link in the value to open what it points to', async () => {
    const user = userEvent.setup();
    const onEdit = vi.fn();
    render(
      <FieldValueAtRest attribute={attribute} onEdit={onEdit}>
        <a href="#care">Care guide</a>
      </FieldValueAtRest>,
    );

    await user.click(screen.getByRole('link', { name: 'Care guide' }));
    expect(onEdit).not.toHaveBeenCalled();
  });
});
