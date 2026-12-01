// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import { MigrationBlockersAlert } from './MigrationBlockersAlert';
import { blueprintMigrationBlockerKinds } from './schemas';

describe('MigrationBlockersAlert', () => {
  it('lists the reasons the server gave, by attribute', () => {
    render(
      <MigrationBlockersAlert
        blockers={[
          {
            kind: blueprintMigrationBlockerKinds.recordSchemaNarrowed,
            attribute_code: null,
          },
          {
            kind: blueprintMigrationBlockerKinds.valueTypeChanged,
            attribute_code: 'price',
          },
        ]}
      />,
    );
    expect(
      screen.getByText(
        'The record schema is stricter, so existing records may not fit.',
      ),
    ).toBeTruthy();
    expect(screen.getByText('price: The value type changed.')).toBeTruthy();
  });

  it('gives a generic reason for a kind it cannot translate', () => {
    render(
      <MigrationBlockersAlert
        blockers={[{ kind: 'future_kind', attribute_code: 'sku' }]}
      />,
    );
    expect(
      screen.getByText(
        'sku: The new revision changes it in a way existing records cannot follow automatically.',
      ),
    ).toBeTruthy();
  });
});
