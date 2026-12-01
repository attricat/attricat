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
        'The record schema adds a requirement existing records may not meet.',
      ),
    ).toBeTruthy();
    expect(screen.getByText('price: The value type changed.')).toBeTruthy();
  });
});
