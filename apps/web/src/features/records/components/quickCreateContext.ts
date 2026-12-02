import { createContext, useContext } from 'react';
import { capabilities } from '../../auth/capabilities';
import { useCan } from '../../auth/useCan';

/**
 * Whether relationship editors may offer to create a record in place. A
 * quick form turns it off for the fields inside it: one level of creating
 * at a time, and "Open full form" for anything deeper.
 */
export const QuickCreateAllowedContext = createContext(true);

/** Whether this editor may offer to create a linked record in place. */
export const useCanQuickCreate = () => {
  const allowed = useContext(QuickCreateAllowedContext);
  const canWrite = useCan(capabilities.recordsWrite);
  return allowed && canWrite;
};
