import { useQueries } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { listGrantTargets, type ScopeType } from './api';
import { scopeTypes } from './constants';
import { useRecordLabels } from '../records/useRecordLabels';
import { workspaceQueryKeys } from './queryKeys';
import type { WorkspaceMember } from './schemas';

/** Names members' role grants, with what each covers below the workspace. */
export const useMemberGrantLabel = (members: readonly WorkspaceMember[]) => {
  const { t } = useTranslation();
  // One role can be granted on several scopes, so a grant names what it covers.
  const narrowScopes = [
    ...new Set(
      members
        .flatMap((member) => member.grants)
        .map((grant) => grant.scope_type)
        // Every record of the workspace is a target; those are looked up by id.
        .filter(
          (scope) =>
            scope !== scopeTypes.workspace && scope !== scopeTypes.record,
        ),
    ),
  ];
  const recordLabels = useRecordLabels(
    members
      .flatMap((member) => member.grants)
      .filter((grant) => grant.scope_type === scopeTypes.record)
      .map((grant) => grant.scope_target_id),
  );
  const grantTargets = useQueries({
    queries: narrowScopes.map((scope) => ({
      queryKey: workspaceQueryKeys.grantTargets(scope),
      queryFn: () => listGrantTargets(scope),
    })),
  });
  const targetLabels = new Map(
    grantTargets
      .flatMap((targets) => targets.data ?? [])
      .map((target) => [target.id, target.label]),
  );
  const scopeLabels: Record<string, string> = {
    [scopeTypes.blueprintFamily]: t('workspace.blueprintFamily'),
    [scopeTypes.contextSubtree]: t('workspace.contextSubtree'),
  };
  return (grant: {
    role_code: string;
    scope_type: ScopeType;
    scope_target_id: string;
  }) =>
    grant.scope_type === scopeTypes.workspace
      ? grant.role_code
      : t('workspace.grantWithTarget', {
          role: grant.role_code,
          target:
            targetLabels.get(grant.scope_target_id) ??
            recordLabels.get(grant.scope_target_id) ??
            scopeLabels[grant.scope_type] ??
            grant.scope_target_id,
        });
};
