import { Alert, Box, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { monoFontFamily } from '../../app/theme';
import { grantDescriptionKey } from '../extensions/extensionPageUtils';
import type { Plan } from './schemas';

type Kind = Plan['actions'][number]['resource_kind'];

/** The kinds worth telling apart before installing, in reading order. */
const summarizedKinds = [
  'blueprint',
  'context',
  'rule',
  'workflow',
  'saved_search',
  'sample_record',
] as const satisfies readonly Kind[];

/** What a ready plan adds to the workspace. */
export const SolutionPlanSummary = ({ plan }: { plan: Plan }) => {
  const { t } = useTranslation();
  const created = plan.actions.filter(({ action }) => action === 'create');
  const counts = summarizedKinds
    .map((kind) => ({
      count: created.filter(({ resource_kind }) => resource_kind === kind)
        .length,
      kind,
    }))
    .filter(({ count }) => count > 0);
  const extensions = plan.extension_requirements.flatMap((requirement) =>
    requirement.install
      ? [{ id: requirement.extension_id, ...requirement.install }]
      : [],
  );
  return (
    <>
      <Typography>{t('solutions.adds')}</Typography>
      <Box component="ul" sx={{ mb: 0, mt: 1, pl: 3 }}>
        {counts.map(({ count, kind }) => (
          <li key={kind}>{t(`solutions.resourceCounts.${kind}`, { count })}</li>
        ))}
      </Box>
      {extensions.map((extension) => (
        <Alert key={extension.id} severity="warning" sx={{ mt: 2 }}>
          {t('solutions.installsExtension', {
            extension: extension.id,
            version: extension.version,
          })}
          {extension.grants.length > 0 && (
            <>
              {' '}
              {t('solutions.grantsPermissions')}
              <Box component="ul" sx={{ mb: 0, mt: 1, pl: 3 }}>
                {extension.grants.map(({ id, kind }) => {
                  const description = grantDescriptionKey(kind, id);
                  return (
                    <li key={`${kind}:${id}`}>
                      <Box component="span" sx={{ fontFamily: monoFontFamily }}>
                        {id}
                      </Box>
                      {description && ` – ${t(description)}`}
                    </li>
                  );
                })}
              </Box>
            </>
          )}
        </Alert>
      ))}
    </>
  );
};
