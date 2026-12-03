import { Box, Chip, Stack, Typography } from '@mui/material';
import { ChevronRightIcon, PlusIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { smallIconSize } from '../../../components/iconSizes';
import { RelationshipPickerIcon } from '../../../components/systemIcons';
import {
  isRecordOption,
  isScopeOption,
  optionKinds,
  type RelationshipOption,
} from './relationshipAutocompleteOptions';

/** What one option of a relationship's list shows. */
export const RelationshipAutocompleteOption = ({
  option,
  text,
}: {
  option: RelationshipOption;
  text: string;
}) => {
  const { t } = useTranslation();
  if (isScopeOption(option))
    return (
      // The chevron says choosing it leads on to that blueprint's records.
      <Stack
        direction="row"
        sx={{ alignItems: 'center', gap: 1, width: '100%' }}
      >
        <Box component="span" sx={{ flex: 1, minWidth: 0 }}>
          {text}
        </Box>
        <Box component="span" sx={{ color: 'text.secondary', display: 'flex' }}>
          <ChevronRightIcon aria-hidden size={smallIconSize} />
        </Box>
      </Stack>
    );
  if (isRecordOption(option))
    return (
      <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
        {text}
        {option.isSample && (
          <Chip color="info" label={t('records.sample')} size="small" />
        )}
      </Stack>
    );
  const creates = option.kind === optionKinds.create;
  return (
    <Stack direction="row" sx={{ alignItems: 'center', gap: 1 }}>
      {creates ? (
        <PlusIcon size={smallIconSize} />
      ) : (
        <RelationshipPickerIcon size={smallIconSize} />
      )}
      <Typography color={creates ? 'primary' : 'textSecondary'} variant="body2">
        {text}
      </Typography>
    </Stack>
  );
};
