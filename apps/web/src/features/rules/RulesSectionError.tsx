import { Box } from '@mui/material';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';

/** A failed load, above the section whose list it left out or outdated. */
export const RulesSectionError = ({
  error,
  onRetry,
}: {
  error: Error | null | undefined;
  onRetry: () => void;
}) =>
  error && (
    <Box sx={{ mt: 3 }}>
      <QueryErrorNotice error={error} onRetry={onRetry} />
    </Box>
  );
