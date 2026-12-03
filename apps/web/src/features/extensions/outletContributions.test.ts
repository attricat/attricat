import { describe, expect, it } from 'vitest';
import type { ExtensionContribution } from './api';
import { contributionKinds, extensionOutlets } from './constants';
import {
  navigationByExtension,
  outletContributions,
} from './outletContributions';

const contribution = (
  id: string,
  options: Partial<ExtensionContribution> = {},
) =>
  ({
    extension_id: 'acme',
    extension_name: 'Acme',
    id,
    kind: contributionKinds.navigation,
    outlet: extensionOutlets.navigation,
    release_id: 'release',
    route: '/app',
    ...options,
  }) as ExtensionContribution;

describe('outletContributions', () => {
  it('mounts navigation only with a route, in the given order', () => {
    const runtime = [
      contribution('b'),
      contribution('no-route', { route: null }),
      contribution('a'),
    ];
    expect(
      outletContributions(runtime, extensionOutlets.navigation, undefined).map(
        ({ id }) => id,
      ),
    ).toEqual(['b', 'a']);
  });

  it('refuses kinds the outlet does not mount, and other outlets', () => {
    const runtime = [
      contribution('panel', { kind: contributionKinds.panel }),
      contribution('elsewhere', { outlet: extensionOutlets.blueprintPanel }),
    ];
    expect(
      outletContributions(runtime, extensionOutlets.navigation, undefined),
    ).toEqual([]);
    expect(
      outletContributions(undefined, extensionOutlets.navigation, undefined),
    ).toEqual([]);
  });
});

it('groups apps by extension and leaves out embedded contributions', () => {
  const groups = navigationByExtension([
    contribution('one'),
    contribution('other', { extension_id: 'beta', extension_name: 'Beta' }),
    contribution('two'),
    contribution('embedded', { kind: contributionKinds.embedded }),
  ]);
  expect(
    groups.map(({ apps, extensionName }) => [
      extensionName,
      apps.map(({ id }) => id),
    ]),
  ).toEqual([
    ['Acme', ['one', 'two']],
    ['Beta', ['other']],
  ]);
});
