import { useRef, useState } from 'react';

/**
 * Leads to the field a finding is about. A finding about other contexts
 * opens the first of them, then its field once the record's values there
 * have loaded.
 */
export const useFindingFieldReveal = ({
  contextId,
  contexts,
  resolved,
  revealField,
  selectContext,
}: {
  contextId: string | null;
  contexts: readonly { id: string; code: string }[] | undefined;
  /** The record's values in the shown context. */
  resolved: { isError: boolean; isFetching: boolean; isSuccess: boolean };
  revealField: (code: string) => void;
  selectContext: (contextId: string) => void;
}) => {
  const changeContextRef = useRef<(contextId: string) => void>(null);
  const [pendingReveal, setPendingReveal] = useState<{
    code: string;
    contextId: string;
    /** The context left; the switch can wait there for unsaved changes. */
    fromContextId: string | null;
  }>();
  const revealFindingField = (
    code: string,
    contextCodes: readonly string[],
  ) => {
    const shown = contexts?.find((context) => context.id === contextId);
    const target = contexts?.find((context) =>
      contextCodes.includes(context.code),
    );
    if (!target || !shown || contextCodes.includes(shown.code)) {
      revealField(code);
      return;
    }
    // Rejected changes stay pending and would be lost with the old context.
    (changeContextRef.current ?? selectContext)(target.id);
    setPendingReveal({ code, contextId: target.id, fromContextId: contextId });
  };
  // The reveal is dropped when another context is chosen first or its values
  // cannot be loaded.
  if (
    pendingReveal !== undefined &&
    (![pendingReveal.contextId, pendingReveal.fromContextId].includes(
      contextId,
    ) ||
      (pendingReveal.contextId === contextId &&
        resolved.isError &&
        !resolved.isFetching))
  )
    setPendingReveal(undefined);
  else if (
    pendingReveal?.contextId === contextId &&
    resolved.isSuccess &&
    !resolved.isFetching
  ) {
    setPendingReveal(undefined);
    revealField(pendingReveal.code);
  }
  return { changeContextRef, revealFindingField };
};
