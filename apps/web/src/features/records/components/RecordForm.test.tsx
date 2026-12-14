// @vitest-environment jsdom
import { createRef } from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { authQueryKeys } from '../../auth/queryKeys';
import { draftEditors } from '../../drafts/constants';
import { draftStorageKey, writeDraft } from '../../drafts/draftStorage';
import { ApiRequestError } from '../../../api/request';
import type { BlueprintWithAttributes, Attribute } from '../api';
import * as hints from '../attributeHints';
import { recordQueryKeys } from '../queryKeys';
import { RecordForm, type RecordFormHandle } from './RecordForm';
import { recordHeadingComponentId } from '../../views/components/blocks/RecordHeadingDefinition';

const native = vi.hoisted(() => ({
  settle: vi.fn(() => Promise.resolve()),
}));
vi.mock('../../extensions/native/nativeRuntime', async (importOriginal) => ({
  ...(await importOriginal<object>()),
  settleNativeHosts: native.settle,
}));

const attribute = (
  code: string,
  overrides: Partial<Attribute> = {},
): Attribute => ({
  code,
  value_type: 'string',
  ...overrides,
});

/**
 * A blueprint whose detail view shows one field with a display component; the
 * form edits it with the paired edit component.
 */
const withDisplayComponent = (
  code: string,
  componentId: string,
  overrides: Partial<Attribute> = {},
) => {
  const result = blueprint([attribute(code, overrides)]);
  result.blueprint.views.detail = {
    type: 'stack',
    children: [
      {
        type: 'field',
        field: code,
        component: { id: componentId, version: 1, props: {} },
      },
    ],
  };
  return result;
};

const blueprint = (attributes: Attribute[]): BlueprintWithAttributes => ({
  blueprint: {
    id: '123e4567-e89b-12d3-a456-426614174000',
    code: 'product',
    name: 'Product',
    status: 'published',
    version: 1,
    views: {},
  },
  attributes,
  table_path_attributes: [],
});

const renderForm = (
  props: Partial<React.ComponentProps<typeof RecordForm>>,
) => {
  const ref = createRef<RecordFormHandle>();
  const onSubmit = vi.fn();
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  client.setQueryData(authQueryKeys.session(), session);
  client.setQueryData(recordQueryKeys.blueprints(), []);
  const tree = (nextProps = props) => (
    <QueryClientProvider client={client}>
      <RecordForm
        blueprint={blueprint([])}
        contextId="123e4567-e89b-12d3-a456-426614174001"
        defaultContextId="123e4567-e89b-12d3-a456-426614174001"
        onCancel={vi.fn()}
        onSubmit={onSubmit}
        ref={ref}
        submitLabel="Save"
        {...nextProps}
      />
    </QueryClientProvider>
  );
  const view = render(tree());
  return {
    ref,
    onSubmit,
    rerenderForm: (next: typeof props) =>
      view.rerender(tree({ ...props, ...next })),
  };
};

const session = { user_id: 'user-1', workspace_id: 'workspace-1' };
const recordId = '123e4567-e89b-12d3-a456-426614174010';
const marketContextId = '123e4567-e89b-12d3-a456-426614174002';
const draftKey = (contextId: string) =>
  draftStorageKey({
    editor: draftEditors.recordCreate,
    resource: [recordId, contextId],
    userId: session.user_id,
    workspaceId: session.workspace_id,
  });
const draftProps = (contextId: string) => ({
  contextId,
  draft: {
    editor: draftEditors.recordCreate,
    resource: [recordId, contextId],
    source: '1',
  },
  initialValues: { title: 'Loaded' },
});
const titleBox = () =>
  screen.getByRole('textbox', { hidden: true, name: 'title' });

afterEach(() => {
  sessionStorage.clear();
});

describe('RecordForm', () => {
  it('only recomputes editor hints for the edited field on a large form', () => {
    const fieldCount = 100;
    const attributes = Array.from({ length: fieldCount }, (_, index) =>
      attribute(`field_${index}`),
    );
    const hint = vi.spyOn(hints, 'attributeHint');
    const { rerenderForm } = renderForm({ blueprint: blueprint(attributes) });
    const inputs = screen.getAllByRole('textbox', { hidden: true });
    expect(inputs).toHaveLength(fieldCount);
    expect(hint).toHaveBeenCalled();
    hint.mockClear();
    fireEvent.change(inputs[0], { target: { value: 'first' } });
    expect(hint.mock.calls.map(([field]) => field.code)).toEqual([
      attributes[0].code,
    ]);
    fireEvent.change(inputs[1], { target: { value: 'second' } });
    expect((inputs[0] as HTMLInputElement).value).toBe('first');
    rerenderForm({ isSubmitting: true });
    expect((inputs[1] as HTMLInputElement).disabled).toBe(true);
  });

  it('focuses the blueprint picker, then the first field it can change', () => {
    const { rerenderForm } = renderForm({ blueprint: undefined });
    expect(document.activeElement).toBe(
      screen.getByRole('combobox', { name: 'Blueprint' }),
    );
    rerenderForm({ isLoadingBlueprint: true });
    rerenderForm({
      blueprint: blueprint([
        attribute('sku', { readonly: true }),
        attribute('title'),
      ]),
      isLoadingBlueprint: false,
    });
    expect(document.activeElement).toBe(titleBox());
  });

  it('submits only after native editors have answered their last input', async () => {
    let settled = () => {};
    native.settle.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          settled = resolve;
        }),
    );
    const { onSubmit } = renderForm({
      blueprint: blueprint([attribute('title')]),
    });
    fireEvent.change(titleBox(), { target: { value: 'Typed' } });
    fireEvent.submit(titleBox().closest('form')!);
    await waitFor(() => expect(native.settle).toHaveBeenCalled());
    expect(onSubmit).not.toHaveBeenCalled();
    // What the editor answered in the meantime is what gets saved.
    fireEvent.change(titleBox(), { target: { value: 'Typed last' } });
    settled();
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          values: [expect.objectContaining({ value: 'Typed last' })],
        }),
      ),
    );
  });

  it('reports a loaded value the user emptied, and only that one', async () => {
    const { onSubmit } = renderForm({
      blueprint: blueprint([attribute('title'), attribute('notes')]),
      initialValues: { title: 'Loaded', notes: '' },
    });
    fireEvent.change(titleBox(), { target: { value: '' } });
    fireEvent.submit(titleBox().closest('form')!);
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({ clearedAttributes: ['title'] }),
      ),
    );
  });

  it('says it is saving, not loading, while the values are submitted', () => {
    renderForm({
      blueprint: blueprint([attribute('title')]),
      isSubmitting: true,
    });
    const submit = screen.getByRole('button', { name: 'Saving…' });
    expect(submit).toHaveProperty('disabled', true);
    expect(
      screen.queryByRole('button', { name: 'Loading blueprint...' }),
    ).toBeNull();
    expect(titleBox()).toHaveProperty('disabled', true);
  });

  it('focuses the first field a migration asks to review', () => {
    renderForm({
      blueprint: blueprint([attribute('title'), attribute('price')]),
      expectedUpdatedAt: '2026-01-01T00:00:00Z',
      migrationReviews: { price: { message: 'Required now' } },
      showAllAttributes: true,
    });
    expect(document.activeElement).toBe(
      screen.getByRole('textbox', { hidden: true, name: 'price' }),
    );
  });

  it.each([false, true])(
    'preserves the values/version baseline across refetches (edited: %s)',
    async (edited) => {
      const originalVersion = '2026-01-01T00:00:00Z';
      const { onSubmit, rerenderForm } = renderForm({
        blueprint: blueprint([attribute('title')]),
        expectedUpdatedAt: originalVersion,
        initialValues: { title: 'Original' },
      });
      if (edited)
        fireEvent.change(titleBox(), { target: { value: 'My edit' } });
      rerenderForm({
        expectedUpdatedAt: '2026-01-02T00:00:00Z',
        initialValues: { title: 'Someone else changed it' },
      });
      expect(titleBox()).toHaveProperty(
        'value',
        edited ? 'My edit' : 'Original',
      );
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() =>
        expect(onSubmit).toHaveBeenCalledWith(
          expect.objectContaining({
            expected_updated_at: originalVersion,
            values: [
              expect.objectContaining({
                value: edited ? 'My edit' : 'Original',
              }),
            ],
          }),
        ),
      );
    },
  );

  it('selects URL editors, blocks invalid programmatic values, saves and clears URLs', async () => {
    const { onSubmit } = renderForm({
      blueprint: withDisplayComponent('website', 'attricat.url_display'),
    });
    const input = screen.getByRole('textbox', { name: 'website' });
    expect(input.getAttribute('type')).toBe('url');
    fireEvent.change(input, { target: { value: 'javascript:alert(1)' } });
    fireEvent.submit(input.closest('form')!);
    await waitFor(() =>
      expect(input.getAttribute('aria-invalid')).toBe('true'),
    );
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.change(input, { target: { value: 'https://example.com/a?b=1' } });
    fireEvent.submit(input.closest('form')!);
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          values: [
            expect.objectContaining({ value: 'https://example.com/a?b=1' }),
          ],
        }),
      ),
    );
    onSubmit.mockClear();
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.submit(input.closest('form')!);
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({ values: [] }),
      ),
    );
  });

  it('dispatches the configured Markdown editor and submits unchanged source', async () => {
    const { onSubmit } = renderForm({
      blueprint: withDisplayComponent(
        'description',
        'attricat.markdown_display',
      ),
    });
    const source = '    code\n\n**Hello**  \nworld\n';
    fireEvent.change(screen.getByRole('textbox', { name: 'description' }), {
      target: { value: source },
    });
    fireEvent.click(screen.getByRole('tab', { name: 'Preview' }));
    expect(screen.getByText('Hello').tagName).toBe('STRONG');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(JSON.stringify(onSubmit.mock.calls[0])).toContain(
      JSON.stringify(source),
    );
  });

  const emailBlueprint = (overrides: Partial<Attribute> = {}) =>
    withDisplayComponent('contact', 'attricat.email_display', overrides);

  it('validates configured email input and preserves case and plus tags on save', async () => {
    const { onSubmit } = renderForm({ blueprint: emailBlueprint() });
    const input = screen.getByRole('textbox', { name: 'contact' });
    expect(input.getAttribute('type')).toBe('email');
    fireEvent.change(input, { target: { value: 'not an email' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(screen.getByText(/single email address/)).toBeTruthy(),
    );
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.change(input, { target: { value: 'Name+tag@Example.com' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce());
    expect(JSON.stringify(onSubmit.mock.calls[0])).toContain(
      'Name+tag@Example.com',
    );
  });

  it('lists missing required fields and goes to them instead of saving', async () => {
    const { onSubmit } = renderForm({
      blueprint: emailBlueprint(),
      requiredAttributes: ['contact'],
    });
    const contact = screen.getByRole('textbox');
    expect(contact).toHaveProperty('required', true);
    expect(
      screen.getByRole('button', { name: '1 required field left to fill' }),
    ).toBeTruthy();
    contact.blur();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    // The summary heading and the action bar status.
    expect(await screen.findAllByText('1 field needs attention')).toHaveLength(
      2,
    );
    expect(onSubmit).not.toHaveBeenCalled();
    await waitFor(() => expect(document.activeElement).toBe(contact));

    contact.blur();
    fireEvent.click(screen.getByRole('button', { name: 'contact' }));
    await waitFor(() => expect(document.activeElement).toBe(contact));
    fireEvent.change(contact, { target: { value: 'name@example.com' } });
    expect(screen.queryByText('1 field needs attention')).toBeNull();
    fireEvent.keyDown(contact, { key: 'Enter', ctrlKey: true });
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({ addAnother: false }),
      ),
    );
  });

  it('marks untouched required fields only once a save is attempted', async () => {
    renderForm({
      blueprint: blueprint([attribute('title'), attribute('sku')]),
      requiredAttributes: ['title', 'sku'],
    });
    const [title, sku] = screen.getAllByRole('textbox');
    fireEvent.change(title, { target: { value: 'Chair' } });
    expect(sku.getAttribute('aria-invalid')).toBe('false');

    fireEvent.change(title, { target: { value: '' } });
    expect(title.getAttribute('aria-invalid')).toBe('true');

    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sku.getAttribute('aria-invalid')).toBe('true'));
  });

  it('opens the tab holding the first field with an error', async () => {
    const result = blueprint([attribute('title'), attribute('price')]);
    result.blueprint.views.detail = {
      type: 'tabs',
      tabs: [
        { label: 'General', children: [{ type: 'field', field: 'title' }] },
        { label: 'Pricing', children: [{ type: 'field', field: 'price' }] },
      ],
    };
    renderForm({ blueprint: result, requiredAttributes: ['price'] });
    expect(
      screen.queryByRole('textbox', { hidden: true, name: 'price' }),
    ).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    const price = await screen.findByRole('textbox', {
      hidden: true,
      name: 'price',
    });
    expect(
      screen
        .getByRole('tab', { name: /Pricing/ })
        .getAttribute('aria-selected'),
    ).toBe('true');
    await waitFor(() => expect(document.activeElement).toBe(price));
  });

  it('opens the accordion holding a missing required field', async () => {
    const result = blueprint([attribute('title'), attribute('price')]);
    result.blueprint.views.detail = {
      type: 'stack',
      children: [
        { type: 'field', field: 'title' },
        {
          type: 'accordion',
          sections: [
            {
              label: 'Pricing',
              children: [{ type: 'field', field: 'price' }],
            },
          ],
        },
      ],
    };
    renderForm({ blueprint: result, requiredAttributes: ['price'] });
    const summary = screen.getByRole('button', { name: /Pricing/ });
    expect(summary.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(
      screen.getByRole('button', { name: '1 required field left to fill' }),
    );
    await waitFor(() =>
      expect(document.activeElement).toBe(
        screen.getByRole('textbox', { hidden: true, name: 'price' }),
      ),
    );
    expect(summary.getAttribute('aria-expanded')).toBe('true');
  });

  it('waits for confirmations shown above the fields and leads to them', async () => {
    const { onSubmit, rerenderForm } = renderForm({
      blueprint: blueprint([attribute('title')]),
      children: (
        <div data-field-code="removed:legacy">
          <input aria-label="Discard legacy" type="checkbox" />
        </div>
      ),
      pendingConfirmations: [
        { id: 'removed:legacy', label: 'Legacy', message: 'Confirm it.' },
      ],
    });
    expect(
      screen.getByRole('button', { name: '1 change to confirm' }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('button', { name: 'Legacy' })).toBeTruthy();
    await waitFor(() =>
      expect(document.activeElement).toBe(
        screen.getByRole('checkbox', { name: 'Discard legacy' }),
      ),
    );
    expect(onSubmit).not.toHaveBeenCalled();
    rerenderForm({ pendingConfirmations: [] });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
  });

  it('goes back to choosing a blueprint, asking first once values are entered', async () => {
    const onChangeBlueprint = vi.fn();
    renderForm({
      blueprint: blueprint([attribute('title')]),
      onChangeBlueprint,
    });
    expect(screen.getByText('Blueprint: Product')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Change blueprint' }));
    expect(onChangeBlueprint).toHaveBeenCalledOnce();

    fireEvent.change(titleBox(), { target: { value: 'Shirt' } });
    fireEvent.click(screen.getByRole('button', { name: 'Change blueprint' }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog.textContent).toContain('Change the blueprint?');
    fireEvent.click(screen.getByRole('button', { name: 'Keep editing' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(onChangeBlueprint).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: 'Change blueprint' }));
    fireEvent.click(
      await screen.findByRole('button', { name: 'Discard and change' }),
    );
    // The blueprint changes once the dialog has closed.
    await waitFor(() => expect(onChangeBlueprint).toHaveBeenCalledTimes(2));
  });

  it('marks and counts the fields the user changed', () => {
    renderForm({
      blueprint: blueprint([attribute('title'), attribute('sku')]),
      initialValues: { title: 'Lamp' },
    });
    const changed = () =>
      // The row carries the mark; the field inside it, its code.
      [...document.querySelectorAll('[data-changed]')].map(
        (row) =>
          row.querySelector<HTMLElement>('[data-field-code]')?.dataset
            .fieldCode,
      );
    expect(changed()).toEqual([]);
    expect(screen.queryByText(/fields? changed/)).toBeNull();
    fireEvent.change(titleBox(), { target: { value: 'Desk lamp' } });
    expect(changed()).toEqual(['title']);
    expect(screen.getByText('1 field changed')).toBeTruthy();
    // Typing the starting value again is no change.
    fireEvent.change(titleBox(), { target: { value: 'Lamp' } });
    expect(changed()).toEqual([]);
  });

  it('submits for another record from its own button', async () => {
    const { onSubmit } = renderForm({
      addAnotherLabel: 'Create and add another',
      blueprint: blueprint([attribute('title')]),
    });
    fireEvent.click(
      screen.getByRole('button', { name: 'Create and add another' }),
    );
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({ addAnother: true }),
      ),
    );
  });

  it.each([
    { context_editable: 'default' as const },
    { extension_type: { available: false } },
  ])('disables restricted email attributes: %j', async (overrides) => {
    const { onSubmit } = renderForm({
      blueprint: emailBlueprint(overrides as Partial<Attribute>),
      contextId: marketContextId,
    });
    const input = screen.getByRole('textbox', { name: 'contact' });
    expect(input).toHaveProperty('disabled', true);
    fireEvent.change(input, { target: { value: 'changed@example.test' } });
    expect(input).toHaveProperty('value', '');
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it.each([{ readonly: true }, { readonly: true, generated: true }])(
    "leaves a field nothing can be entered in out of a new record's form: %j",
    (overrides) => {
      renderForm({
        blueprint: emailBlueprint(overrides as Partial<Attribute>),
      });
      expect(screen.queryByRole('textbox', { name: 'contact' })).toBeNull();
    },
  );

  it('keeps a read-only field that already holds a value, disabled', () => {
    renderForm({
      blueprint: emailBlueprint({ readonly: true }),
      initialValues: { contact: 'given@example.test' },
    });
    const input = screen.getByRole('textbox', { name: 'contact' });
    expect(input).toHaveProperty('disabled', true);
    expect(input).toHaveProperty('value', 'given@example.test');
  });

  it('restores an email draft only on request and validates it', async () => {
    writeDraft(draftKey(marketContextId), {
      savedAt: new Date().toISOString(),
      source: null,
      value: { fields: { contact: 'invalid draft' } },
    });
    const { onSubmit } = renderForm({
      ...draftProps(marketContextId),
      blueprint: emailBlueprint(),
      initialValues: { contact: 'saved@example.test' },
    });
    await screen.findByRole('dialog', { name: 'Restore unsaved draft?' });
    expect(
      screen.getByRole('textbox', { hidden: true, name: 'contact' }),
    ).toHaveProperty('value', 'saved@example.test');
    fireEvent.click(screen.getByRole('button', { name: 'Restore draft' }));
    expect(
      await screen.findByRole('textbox', { name: 'contact' }),
    ).toHaveProperty('value', 'invalid draft');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/single email address/)).toBeTruthy();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  const colorBlueprint = (overrides: Partial<Attribute> = {}) => {
    const result = blueprint([attribute('hex', overrides)]);
    result.blueprint.views.detail = {
      type: 'tabs',
      tabs: [
        {
          label: 'Color',
          children: [
            {
              type: 'section',
              children: [
                {
                  type: 'field',
                  field: 'hex',
                  component: {
                    id: 'attricat.color_edit',
                    version: 1,
                    props: {},
                  },
                },
              ],
            },
          ],
        },
      ],
    };
    return result;
  };

  // The hex text is typed in a popover opened from beside the picker.
  const openHexValue = async () => {
    fireEvent.click(
      await screen.findByRole('button', { name: 'Edit hex value of hex' }),
    );
    return screen.getByRole('textbox', { name: 'hex' });
  };
  // Enter closes it, returning the rest of the form to assistive technology.
  const typeHexValue = async (value: string) => {
    const text = await openHexValue();
    fireEvent.change(text, { target: { value } });
    fireEvent.keyDown(text, { key: 'Enter' });
    return screen.findByRole('button', { name: 'Save' });
  };

  it.each([false, true])(
    'validates and saves configured colors with showAll=%s',
    async (showAllAttributes) => {
      const { onSubmit } = renderForm({
        blueprint: colorBlueprint(),
        showAllAttributes,
      });
      fireEvent.click(await typeHexValue('#fff'));
      await waitFor(() =>
        expect(screen.getAllByText(/Enter a six-digit/).length).toBeGreaterThan(
          0,
        ),
      );
      expect(onSubmit).not.toHaveBeenCalled();
      fireEvent.click(await typeHexValue('#aBcDeF'));
      await waitFor(() =>
        expect(onSubmit).toHaveBeenCalledWith(
          expect.objectContaining({
            values: [
              expect.objectContaining({
                attribute_code: 'hex',
                value: '#aBcDeF',
              }),
            ],
          }),
        ),
      );
    },
  );

  it.each([{ context_editable: 'default' as const }])(
    'does not mutate restricted colors: %j',
    async (overrides) => {
      const { onSubmit } = renderForm({
        blueprint: colorBlueprint(overrides),
        contextId: marketContextId,
      });
      expect(
        screen.getByRole('button', { name: 'Edit hex value of hex' }),
      ).toHaveProperty('disabled', true);
      const picker = screen.getByLabelText('Pick color for hex');
      expect(picker).toHaveProperty('disabled', true);
      fireEvent.change(picker, { target: { value: '#ffffff' } });
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() =>
        expect(onSubmit).toHaveBeenCalledWith(
          expect.objectContaining({ values: [] }),
        ),
      );
    },
  );

  it('rejects clearing required colors', async () => {
    const { onSubmit } = renderForm({
      blueprint: colorBlueprint(),
      requiredAttributes: ['hex'],
      initialValues: { hex: '#ffffff' },
    });
    fireEvent.click(await typeHexValue(''));
    await waitFor(() =>
      expect(
        screen.getByRole('group', { name: 'hex' }).querySelector('.Mui-error'),
      ).toBeTruthy(),
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('restores color drafts', async () => {
    writeDraft(draftKey(marketContextId), {
      savedAt: new Date().toISOString(),
      source: JSON.stringify(['1', JSON.stringify({ hex: '' })]),
      value: { fields: { hex: '#aBcDeF' } },
    });
    renderForm({
      blueprint: colorBlueprint(),
      ...draftProps(marketContextId),
      initialValues: { hex: '' },
    });
    await screen.findByRole('dialog', { name: 'Restore unsaved draft?' });
    expect(screen.queryByText('#aBcDeF')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Restore draft' }));
    expect(await screen.findByText('#aBcDeF')).toBeTruthy();
    expect(await openHexValue()).toHaveProperty('value', '#aBcDeF');
    expect(screen.getByLabelText('Pick color for hex')).toHaveProperty(
      'value',
      '#abcdef',
    );
  });

  it('does not interpret ordinary strings as configured colors', async () => {
    const { onSubmit } = renderForm({
      blueprint: blueprint([attribute('hex')]),
      initialValues: { hex: 'red' },
    });
    expect(screen.queryByLabelText('Pick color for hex')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          values: [expect.objectContaining({ value: 'red' })],
        }),
      ),
    );
  });

  it('offers a context draft and applies it only when restored', async () => {
    writeDraft(draftKey(marketContextId), {
      savedAt: new Date().toISOString(),
      source: JSON.stringify(['1', JSON.stringify({ title: 'Loaded' })]),
      value: { fields: { title: 'Draft title' } },
    });
    renderForm({
      blueprint: blueprint([attribute('title')]),
      ...draftProps(marketContextId),
    });

    await screen.findByRole('dialog', { name: 'Restore unsaved draft?' });
    expect(screen.queryByText(/source has changed/)).toBeNull();
    expect(titleBox()).toHaveProperty('value', 'Loaded');
    fireEvent.click(screen.getByRole('button', { name: 'Restore draft' }));
    expect(titleBox()).toHaveProperty('value', 'Draft title');
  });

  it('does not offer a draft from another context', () => {
    writeDraft(draftKey(marketContextId), {
      savedAt: new Date().toISOString(),
      source: null,
      value: { fields: { title: 'Draft title' } },
    });
    renderForm({
      blueprint: blueprint([attribute('title')]),
      ...draftProps('123e4567-e89b-12d3-a456-426614174001'),
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(titleBox()).toHaveProperty('value', 'Loaded');
  });

  it('warns when the record changed since the draft was saved', async () => {
    writeDraft(draftKey(marketContextId), {
      savedAt: new Date().toISOString(),
      source: JSON.stringify(['1', JSON.stringify({ title: 'Older' })]),
      value: { fields: { title: 'Draft title' } },
    });
    renderForm({
      blueprint: blueprint([attribute('title')]),
      ...draftProps(marketContextId),
    });
    expect(await screen.findByText(/source has changed/)).toBeTruthy();
  });

  it('renders editable attributes the detail view omits so they can be saved', async () => {
    const result = blueprint([
      attribute('title'),
      attribute('sku'),
      attribute('notes'),
      attribute('internal', { tags: ['hidden:form'] }),
    ]);
    result.blueprint.record_schema = {
      type: 'object',
      required: ['title', 'sku'],
    };
    result.blueprint.views.detail = {
      type: 'stack',
      children: [
        {
          type: 'stack',
          // The heading only displays values, so its fields are edited first.
          component: { id: recordHeadingComponentId, version: 1, props: {} },
          children: [{ type: 'field', field: 'title' }],
        },
        { type: 'field', field: 'notes' },
      ],
    };
    const { onSubmit } = renderForm({ blueprint: result });
    expect(screen.getByText('Other attributes')).toBeTruthy();
    const notes = screen.getByRole('textbox', { name: 'notes' });
    expect(
      titleBox().compareDocumentPosition(notes) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(screen.queryByRole('textbox', { name: 'internal' })).toBeNull();
    fireEvent.change(titleBox(), { target: { value: 'Shirt' } });
    fireEvent.change(screen.getByRole('textbox', { name: 'sku' }), {
      target: { value: 'SKU-1' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce());
  });

  it('lets a new record give a required readonly attribute its first value', async () => {
    const result = blueprint([
      attribute('title'),
      attribute('code', { readonly: true }),
      attribute('internal_id', { readonly: true }),
    ]);
    result.blueprint.record_schema = {
      type: 'object',
      required: ['title', 'code'],
    };
    const { onSubmit } = renderForm({ blueprint: result });
    const code = screen.getByRole('textbox', { name: 'code' });
    expect((code as HTMLInputElement).disabled).toBe(false);
    // An optional readonly attribute stays protected.
    expect(screen.queryByRole('textbox', { name: 'internal_id' })).toBeNull();
    fireEvent.change(titleBox(), { target: { value: 'Diesel' } });
    fireEvent.change(code, { target: { value: 'diesel' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce());
  });

  it('names a cleared schema-required field as required', () => {
    const result = blueprint([attribute('title')]);
    result.blueprint.record_schema = { type: 'object', required: ['title'] };
    renderForm({ blueprint: result });
    expect(titleBox()).toHaveProperty('required', true);

    fireEvent.change(titleBox(), { target: { value: 'Shirt' } });
    fireEvent.change(titleBox(), { target: { value: '   ' } });

    expect(screen.getByText('A value is required.')).toBeTruthy();
    expect(
      screen.getByRole('button', { name: '1 required field left to fill' }),
    ).toBeTruthy();
  });

  it('offers a required field hidden from forms once when the detail view has no layout', () => {
    const result = blueprint([
      attribute('title'),
      attribute('code', { tags: ['hidden:form'] }),
    ]);
    result.blueprint.record_schema = { type: 'object', required: ['code'] };
    result.blueprint.views.detail = { type: 'table', columns: [] } as never;
    renderForm({ blueprint: result });

    expect(screen.getAllByRole('textbox', { name: 'code' })).toHaveLength(1);
    expect(screen.queryByText('Other attributes')).toBeNull();
  });

  it('offers a required field hidden from forms when the blueprint has no detail view', () => {
    const result = blueprint([
      attribute('title'),
      attribute('code', { tags: ['hidden:form'] }),
      attribute('notes', { tags: ['hidden:form'] }),
    ]);
    result.blueprint.record_schema = { type: 'object', required: ['code'] };
    delete result.blueprint.views.detail;
    renderForm({ blueprint: result });

    expect(screen.getAllByRole('textbox', { name: 'code' })).toHaveLength(1);
    expect(screen.getByText('Other attributes')).toBeTruthy();
    expect(screen.queryByRole('textbox', { name: 'notes' })).toBeNull();
  });

  it('persists edited fields without file or readonly attributes', async () => {
    renderForm({
      blueprint: blueprint([
        attribute('title'),
        attribute('managed', { readonly: true }),
        attribute('photos', { value_type: 'file' }),
      ]),
      ...draftProps(marketContextId),
      initialValues: { managed: 'System', photos: 'file-id', title: 'Loaded' },
    });
    fireEvent.change(titleBox(), { target: { value: 'Edited' } });
    await waitFor(() =>
      expect(
        JSON.parse(sessionStorage.getItem(draftKey(marketContextId)) ?? '{}')
          .value,
      ).toEqual({ fields: { title: 'Edited' } }),
    );
  });

  it('shows declarative check violations on their fields and summarizes the rest', () => {
    const error = new ApiRequestError(
      422,
      'Record checks failed',
      'record_check_failed',
      {
        violations: [
          {
            source: 'record_check',
            code: 'valid-range',
            message: 'Valid until must not be before valid from',
            contexts: ['default'],
            attributes: ['valid_until'],
            evidence: {},
          },
          {
            source: 'record_check',
            code: 'facility-of-supplier',
            message: 'Facility must belong to the supplier',
            contexts: ['default'],
            attributes: [],
            evidence: {},
          },
        ],
      },
    );
    renderForm({
      blueprint: blueprint([attribute('title'), attribute('valid_until')]),
      error,
    });
    expect(
      screen.getByText(
        'Valid until must not be before valid from (contexts: default)',
      ),
    ).toBeTruthy();
    expect(
      screen.getByText("The record doesn't pass its checks."),
    ).toBeTruthy();
    expect(
      screen.getByText(
        'Facility must belong to the supplier (contexts: default)',
      ),
    ).toBeTruthy();

    fireEvent.change(
      screen.getByRole('textbox', { hidden: true, name: 'valid until' }),
      {
        target: { value: 'fixed' },
      },
    );
    expect(
      screen.queryByText(
        'Valid until must not be before valid from (contexts: default)',
      ),
    ).toBeNull();
  });
});
