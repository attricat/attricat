// @vitest-environment jsdom
import { fireEvent, render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import { CatalogSolutionIcon } from './CatalogSolutionIcon';

const iconOf = (container: HTMLElement) => container.querySelector('img');
const fallbackOf = (container: HTMLElement) =>
  container.querySelector('svg.lucide');

describe('CatalogSolutionIcon', () => {
  it('loads the icon the catalogue serves for the pack', () => {
    const { container } = render(
      <CatalogSolutionIcon hasIcon packId="attricat.plm" />,
    );
    const icon = iconOf(container)!;
    expect(icon.getAttribute('src')).toBe(
      '/api/solution-packs/catalog/attricat.plm/icon',
    );
    fireEvent.load(icon);
    expect(getComputedStyle(icon).visibility).toBe('visible');
  });

  it('shows the solution icon when the pack has none or it fails', () => {
    const none = render(
      <CatalogSolutionIcon hasIcon={false} packId="attricat.plm" />,
    );
    expect(iconOf(none.container)).toBeNull();
    expect(fallbackOf(none.container)).not.toBeNull();

    const failing = render(
      <CatalogSolutionIcon hasIcon packId="attricat.plm" />,
    );
    fireEvent.error(iconOf(failing.container)!);
    expect(iconOf(failing.container)).toBeNull();
    expect(fallbackOf(failing.container)).not.toBeNull();
  });
});
