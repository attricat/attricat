import { DiagramNode, HintDiagram } from './HintDiagram';
import { useHintTranslation } from './useHintTranslation';

const nodeWidth = 184;
const columns = [1, 220, 439] as const;
const rowCenters = [60, 180, 300] as const;
const permissions = [
  'records.read',
  'records.write',
  'records.publish',
] as const;
// Built-in roles, by how many of these permissions each holds.
const roles = [
  { code: 'viewer', granted: 1 },
  { code: 'editor', granted: 2 },
  { code: 'admin', granted: 3 },
] as const;

/** Each built-in role can do a little more than the one above it. */
export const PermissionsDiagram = () => {
  const { t } = useHintTranslation();
  return (
    <HintDiagram label={t('permissions.diagram')}>
      {roles.map(({ code, granted }, row) =>
        permissions.map((permission, column) => {
          const allowed = column < granted;
          return (
            <DiagramNode
              beat={row + column}
              center={rowCenters[row]!}
              code={permission}
              highlighted={allowed}
              key={`${code}:${permission}`}
              tag={allowed ? '✓' : '–'}
              title={t(`translation:auth.sampleRoles.${code}`)}
              width={nodeWidth}
              x={columns[column]!}
            />
          );
        }),
      )}
    </HintDiagram>
  );
};
