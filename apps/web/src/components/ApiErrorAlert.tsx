import { Alert, AlertTitle, Box, Typography } from '@mui/material';
import type { SxProps, Theme } from '@mui/material';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  checkViolationError,
  type CheckViolation,
} from '../api/checkViolations';
import { useViolationText } from './useViolationText';
import { errorMessage } from '../api/errors';

type Props = {
  id?: string;
  title: string;
  violations: readonly CheckViolation[];
  sx?: SxProps<Theme>;
};

/** Lists failed checks, conditions or rules reported by the API. */
const CheckViolationsAlert = ({ id, title, violations, sx }: Props) => {
  const violationText = useViolationText();
  return (
    <Alert id={id} severity="error" sx={sx}>
      <AlertTitle>{title}</AlertTitle>
      {violations.length > 0 && (
        <Box component="ul" sx={{ my: 0, pl: 3 }}>
          {violations.map((violation, index) => (
            <li key={`${violation.source}:${violation.code}:${index}`}>
              <Typography variant="body2">
                {violationText(violation)}
              </Typography>
            </li>
          ))}
        </Box>
      )}
    </Alert>
  );
};

/**
 * Shows an API failure, listing its check violations when it has any. Pass
 * `violations` to list a subset, for example those not shown on form fields.
 */
export const ApiErrorAlert = ({
  error,
  violations,
  action,
  id,
  sx,
}: {
  /** Nothing is shown while there is no error. */
  error: Error | null | undefined;
  violations?: readonly CheckViolation[];
  /** Offered for errors other than check violations, such as a retry. */
  action?: ReactNode;
  /** Lets a field name the alert in `aria-describedby`. */
  id?: string;
  sx?: SxProps<Theme>;
}) => {
  // errorMessage translates through i18next; subscribe to language changes.
  useTranslation();
  if (!error) return null;
  const checks = checkViolationError(error);
  if (!checks)
    return (
      <Alert action={action} id={id} severity="error" sx={sx}>
        {errorMessage(error)}
      </Alert>
    );
  return (
    <CheckViolationsAlert
      id={id}
      sx={sx}
      title={errorMessage(error)}
      violations={violations ?? checks.violations}
    />
  );
};
