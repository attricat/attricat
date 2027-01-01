import {
  Autocomplete,
  FormControlLabel,
  Stack,
  Switch,
  TextField,
} from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { PublicationChannelChecks } from './api';
import { requiredRuleCodesFromInput } from './channelChecks';
import { MAX_REQUIRED_RULE_CODES } from './constants';

type Props = {
  disabled: boolean;
  requiredRuleCodes: readonly string[];
  requireValidRecord: boolean;
  ruleCodes: readonly string[];
  onChange: (checks: PublicationChannelChecks) => void;
};

/** Edits the checks a record must pass before publication to a channel. */
export const ChannelChecksEditor = ({
  disabled,
  requiredRuleCodes,
  requireValidRecord,
  ruleCodes,
  onChange,
}: Props) => {
  const { t } = useTranslation();
  // Input beyond the API limit is not applied; say so instead of ignoring it.
  const [overLimit, setOverLimit] = useState(false);
  return (
    <Stack spacing={1}>
      <FormControlLabel
        control={
          <Switch
            checked={requireValidRecord}
            disabled={disabled}
            onChange={(_, checked) =>
              onChange({ require_valid_record: checked })
            }
          />
        }
        label={t('exports.requireValidRecord')}
      />
      <Autocomplete
        // The page has no Save button: leaving the field applies a typed code.
        autoSelect
        disabled={disabled}
        freeSolo
        multiple
        onChange={(event, values, reason) => {
          // Opening the list highlights a rule already required, and leaving
          // the field chooses the highlighted one, which would remove it.
          if (reason === 'removeOption' && event.type === 'blur') return;
          const codes = requiredRuleCodesFromInput(values);
          const exceeded = codes.length > MAX_REQUIRED_RULE_CODES;
          setOverLimit(exceeded);
          if (!exceeded) onChange({ required_rule_codes: codes });
        }}
        options={ruleCodes}
        renderInput={(params) => (
          <TextField
            {...params}
            error={overLimit}
            helperText={t(
              overLimit
                ? 'exports.requiredRulesLimit'
                : 'exports.requiredRulesHelp',
              { max: MAX_REQUIRED_RULE_CODES },
            )}
            label={t('exports.requiredRules')}
          />
        )}
        value={[...requiredRuleCodes]}
      />
    </Stack>
  );
};
