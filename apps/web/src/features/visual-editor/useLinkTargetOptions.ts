import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { blueprintKinds } from '../blueprints/constants';
import { blueprintCatalogueOptions } from '../blueprints/queryOptions';
import type { TargetOption } from './components/TargetBlueprintsField';

/** The record blueprints a link attribute can point to. */
export const useLinkTargetOptions = (): readonly TargetOption[] => {
  const catalogue = useQuery(blueprintCatalogueOptions());
  return useMemo(
    () =>
      (catalogue.data ?? [])
        .filter(({ kind }) => kind === blueprintKinds.record)
        .map(({ code, name }) => ({ code, name })),
    [catalogue.data],
  );
};
