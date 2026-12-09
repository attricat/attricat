// @vitest-environment jsdom
import { fireEvent, render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import { MarketplaceExtensionIcon } from './MarketplaceExtensionIcon';

const repository = 'github:acme/widget';
const iconOf = (container: HTMLElement) => container.querySelector('img');
const placeholderOf = (container: HTMLElement) =>
  container.querySelector('.MuiSkeleton-root');
const fallbackOf = (container: HTMLElement) =>
  container.querySelector('svg.lucide');

describe('MarketplaceExtensionIcon', () => {
  it('shows a placeholder until the icon loads, then the icon', () => {
    const { container } = render(
      <MarketplaceExtensionIcon hasIcon repository={repository} />,
    );
    const icon = iconOf(container)!;
    expect(icon.getAttribute('src')).toBe(
      '/api/extension-registries/extensions/acme/widget/icon',
    );
    expect(getComputedStyle(icon).visibility).toBe('hidden');
    expect(placeholderOf(container)).not.toBeNull();

    fireEvent.load(icon);
    expect(getComputedStyle(icon).visibility).toBe('visible');
    expect(placeholderOf(container)).toBeNull();
  });

  it('falls back to the extension icon when the icon fails to load', () => {
    const { container } = render(
      <MarketplaceExtensionIcon hasIcon repository={repository} />,
    );
    fireEvent.error(iconOf(container)!);
    expect(iconOf(container)).toBeNull();
    expect(fallbackOf(container)).not.toBeNull();
  });

  it('requests nothing for an entry without an icon', () => {
    const { container } = render(
      <MarketplaceExtensionIcon hasIcon={false} repository={repository} />,
    );
    expect(iconOf(container)).toBeNull();
    expect(placeholderOf(container)).toBeNull();
    expect(fallbackOf(container)).not.toBeNull();
  });
});
