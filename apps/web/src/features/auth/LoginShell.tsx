import { Stack, Typography } from '@mui/material';
import { type ReactNode, useEffect, useRef } from 'react';
import { useInitialFocus } from '../../components/initialFocus';
import { authFormWidth } from './AuthFormShell';

/** The heading levels a sign-in step's title takes. */
export type LoginTitleComponent = 'h1' | 'h2';

/** Marks a step's title, which a step without fields focuses. */
const loginTitleAttribute = 'data-login-title';

/**
 * The title of a sign-in step: `h1` on its own page, `h2` under another
 * page's heading.
 */
export const LoginTitle = ({
  children,
  component = 'h1',
}: {
  children: ReactNode;
  component?: LoginTitleComponent;
}) => (
  <Typography
    component={component}
    sx={{ outline: 'none', overflowWrap: 'anywhere' }}
    tabIndex={-1}
    variant="h3"
    {...{ [loginTitleAttribute]: true }}
  >
    {children}
  </Typography>
);

const loginStepSx = { maxWidth: authFormWidth, width: '100%' } as const;

/**
 * One sign-in step; `LoginLayout` frames it. A step with `onSubmit` is a form
 * that focuses its first field. A step without one, such as a choice or a
 * step that holds its own form, focuses its title so focus does not fall to
 * the page when the previous step goes away.
 */
export const LoginShell = ({
  children,
  onSubmit,
}: {
  children: ReactNode;
  onSubmit?: () => void;
}) =>
  onSubmit ? (
    <LoginForm onSubmit={onSubmit}>{children}</LoginForm>
  ) : (
    <LoginStack>{children}</LoginStack>
  );

const LoginForm = ({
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
      sx={loginStepSx}
      useFlexGap
    >
      {children}
    </Stack>
  );
};

const LoginStack = ({ children }: { children: ReactNode }) => {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current
      ?.querySelector<HTMLElement>(`[${loginTitleAttribute}]`)
      ?.focus();
  }, []);
  return (
    <Stack ref={ref} spacing={4} sx={loginStepSx} useFlexGap>
      {children}
    </Stack>
  );
};
