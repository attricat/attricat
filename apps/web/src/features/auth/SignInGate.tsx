import type { ReactNode } from 'react';
import { AppLoading } from '../../components/LoadingState';
import { useSignInLookups } from './useSignInLookups';

/**
 * Keeps the app's loading screen until a sign-in form can show, rather than
 * moving it into the sign-in frame for a moment. The app shell renders this,
 * so the lookups stay in its chunk instead of adding one to the sign-in page.
 */
export const SignInGate = ({ children }: { children: ReactNode }) =>
  useSignInLookups().pending ? <AppLoading /> : children;
