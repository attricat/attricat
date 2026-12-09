import { TextField } from '@mui/material';
import { useTranslation } from 'react-i18next';

type CredentialFieldProps = {
  disabled?: boolean;
  onChange: (value: string) => void;
  value: string;
};

/** The email of an existing account, as password managers expect it. */
export const SignInEmailField = ({
  disabled,
  onChange,
  value,
}: CredentialFieldProps) => {
  const { t } = useTranslation();
  return (
    <TextField
      autoComplete="username"
      disabled={disabled}
      label={t('auth.email')}
      onChange={(event) => onChange(event.target.value)}
      type="email"
      value={value}
    />
  );
};

/** The password of an existing account. */
export const SignInPasswordField = ({
  disabled,
  onChange,
  value,
}: CredentialFieldProps) => {
  const { t } = useTranslation();
  return (
    <TextField
      autoComplete="current-password"
      disabled={disabled}
      label={t('auth.password')}
      onChange={(event) => onChange(event.target.value)}
      type="password"
      value={value}
    />
  );
};

/**
 * The signed-in or recovering account's email, hidden, in a form that sets a
 * password. Password managers read it to tell which saved login the new
 * password belongs to; without one they may fill the wrong password field.
 */
export const AccountUsernameField = ({ email }: { email: string }) => (
  <input
    autoComplete="username"
    hidden
    name="username"
    readOnly
    type="email"
    value={email}
  />
);
