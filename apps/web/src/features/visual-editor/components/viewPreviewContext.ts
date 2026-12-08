import { createContext, useContext, type ReactNode } from 'react';

/**
 * Renders the blueprint's views as people see them, from the draft being
 * edited and opened on view `view`, with a record to fill them from. Given
 * by an editor that can check its draft; `null` without one.
 */
export type RenderViewPreview = (view: string) => ReactNode;

export const ViewPreviewContext = createContext<RenderViewPreview | null>(null);

export const useViewPreview = () => useContext(ViewPreviewContext);
