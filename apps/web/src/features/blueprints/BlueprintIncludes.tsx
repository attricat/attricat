import { List, ListItem, ListItemText, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { z } from 'zod';
import { RouterLink } from '../../components/RouterLink';
import { lexiconText } from '../lexicon/lexicon';
import { blueprintCatalogueOptions } from './queryOptions';

const includesSchema = z.array(
  z.looseObject({
    alias: z.string(),
    code: z.string(),
    version: z.number().int(),
  }),
);

/** The mixins a blueprint revision includes, each a link to its blueprint. */
export const BlueprintIncludes = ({ includes }: { includes: unknown }) => {
  const { t } = useTranslation();
  const catalogue = useQuery(blueprintCatalogueOptions());
  const parsed = includesSchema.safeParse(includes).data ?? [];
  if (parsed.length === 0)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('blueprints.noIncludes')}
      </Typography>
    );
  return (
    <List aria-label={t('blueprints.includes')} dense disablePadding>
      {parsed.map(({ alias, code, version }) => {
        const included = catalogue.data?.find(
          (blueprint) => blueprint.code === code,
        );
        const name = included ? lexiconText(included.name) : code;
        return (
          <ListItem disableGutters key={alias}>
            <ListItemText
              primary={
                included ? (
                  <RouterLink
                    params={{ blueprintId: included.id }}
                    search={{ version }}
                    to="/manage/blueprints/$blueprintId"
                    underline="hover"
                  >
                    {name}
                  </RouterLink>
                ) : (
                  name
                )
              }
              secondary={t('blueprints.include', { alias, code, version })}
            />
          </ListItem>
        );
      })}
    </List>
  );
};
