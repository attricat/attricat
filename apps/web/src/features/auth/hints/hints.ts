import type { DocumentationPage } from '../../../app/documentation';

/** A product hint shown beside the sign-in form, and the page it links to. */
export const signInHints = [
  { id: 'contexts', page: 'contexts' },
  { id: 'words', page: 'searchSyntax' },
  { id: 'path', page: 'searchSyntax' },
  { id: 'ranges', page: 'searchSyntax' },
  { id: 'wildcard', page: 'searchSyntax' },
  { id: 'incoming', page: 'searchSyntax' },
  { id: 'global', page: 'searchSyntax' },
  { id: 'revisions', page: 'revisions' },
  { id: 'publishing', page: 'publishing' },
  { id: 'rules', page: 'rules' },
  { id: 'workflows', page: 'workflows' },
  { id: 'history', page: 'records' },
  { id: 'extensions', page: 'extensions' },
  { id: 'permissions', page: 'permissions' },
] as const satisfies readonly { id: string; page: DocumentationPage }[];

export type SignInHintId = (typeof signInHints)[number]['id'];

export const randomHint = () =>
  signInHints[Math.floor(Math.random() * signInHints.length)]!;
