import { Stack, Typography } from '@mui/material';
import type { ReactNode } from 'react';
import { useInitialFocus } from '../../components/initialFocus';
import { authFormWidth } from './AuthFormShell';

export const LoginTitle = ({ children }: { children: ReactNode }) => (
  <Typography component="h1" sx={{ overflowWrap: 'anywhere' }} variant="h3">
    {children}
  </Typography>
);

/** The form of one sign-in step; `LoginLayout` frames it. */
export const LoginShell = ({
  children,
  onSubmit,
}: {
  children: ReactNode;
  onSubmit: () => void;
}) => {
  const formRef = useInitialFocus<HTMLFormElement>();
  return (
    <Stack
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
      ref={formRef}
      spacing={4}
      sx={{ maxWidth: authFormWidth, width: '100%' }}
      useFlexGap
    >
      {children}
    </Stack>
  );
};
