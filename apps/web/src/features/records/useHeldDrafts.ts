import { useEffect, useState } from 'react';
import { useLatestCallback } from '../../components/useLatestCallback';

/** Values that failed validation and stay with their field, by attribute. */
export const useHeldDrafts = (
  editableCodes: readonly string[],
  onHeldDraftsChange?: (held: boolean) => void,
) => {
  const [drafts, setDrafts] = useState<Readonly<Record<string, string>>>({});
  // A field that stops being editable, say locked by a status, can't show one.
  const codes = Object.keys(drafts).filter((code) =>
    editableCodes.includes(code),
  );
  const hasDrafts = codes.length > 0;
  const report = useLatestCallback((held: boolean) =>
    onHeldDraftsChange?.(held),
  );
  useEffect(() => {
    report(hasDrafts);
    return () => report(false);
  }, [hasDrafts, report]);
  return {
    drafts,
    /** Attributes whose held draft shows in an editable field. */
    codes,
    hasDrafts,
    /** Keeps a field's draft, or forgets it when undefined. */
    hold: (code: string, draft: string | undefined) =>
      setDrafts((held) => {
        const next = { ...held };
        if (draft === undefined) delete next[code];
        else next[code] = draft;
        return next;
      }),
    /** Forgets the drafts of fields that were given another value. */
    forget: (replaced: readonly string[]) =>
      setDrafts((held) =>
        Object.fromEntries(
          Object.entries(held).filter(([code]) => !replaced.includes(code)),
        ),
      ),
  };
};
