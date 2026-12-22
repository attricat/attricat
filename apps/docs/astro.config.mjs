import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import starlightOpenAPI, { openAPISidebarGroups } from 'starlight-openapi';

const polish = (label) => ({ pl: label });

// Extension authoring guides live in the extension SDK repository.
const sdkGuides = 'https://github.com/attricat/attricat-extension-sdk/blob/main/docs';
const movedExtensionGuides = Object.fromEntries(
  ['manifest', 'server', 'native', 'ui-kit', 'client', 'operations', 'exports'].flatMap((page) => [
    [`/extensions/${page}`, `${sdkGuides}/${page}.md`],
    [`/pl/extensions/${page}`, `${sdkGuides}/${page}.md`],
  ]),
);

export default defineConfig({
  site: 'https://docs.attricat.com',
  // Keep links to renamed pages working.
  redirects: {
    '/guides/entities': '/guides/records/',
    '/pl/guides/entities': '/pl/guides/records/',
    ...movedExtensionGuides,
  },
  integrations: [
    starlight({
      title: 'Attricat Docs',
      logo: {
        dark: './src/assets/wordmark-dark.svg',
        light: './src/assets/wordmark-light.svg',
        alt: 'Attricat',
        replacesTitle: true,
      },
      plugins: [
        // Operation pages generated from the API's own OpenAPI description.
        starlightOpenAPI([
          {
            base: 'reference/api-operations',
            schema: '../../contracts/openapi.json',
            sidebar: { label: 'API operations' },
          },
        ]),
      ],
      customCss: ['./src/styles/brand.css'],
      components: {
        SocialIcons: './src/components/SocialIcons.astro',
      },
      description: 'Documentation for building, using, extending, and operating an Attricat catalog.',
      defaultLocale: 'root',
      locales: {
        root: { label: 'English', lang: 'en' },
        pl: { label: 'Polski', lang: 'pl' },
      },
      social: [
        {
          icon: 'github',
          label: 'Attricat on GitHub',
          href: 'https://github.com/attricat/attricat',
        },
      ],
      sidebar: [
        {
          label: 'Get started',
          translations: polish('Na początek'),
          items: [
            {
              label: 'Introduction',
              slug: 'introduction',
              translations: polish('Wprowadzenie'),
            },
            {
              label: 'Core concepts',
              slug: 'start/concepts',
              translations: polish('Podstawowe pojęcia'),
            },
            {
              label: 'Quickstart',
              slug: 'start/quickstart',
              translations: polish('Szybki start'),
            },
          ],
        },
        {
          label: 'Use Attricat',
          translations: polish('Korzystanie z Attricat'),
          items: [
            {
              label: 'Explore records',
              slug: 'guides/explore',
              translations: polish('Przeglądanie rekordów'),
            },
            {
              label: 'Search syntax',
              slug: 'guides/search-syntax',
              translations: polish('Składnia wyszukiwania'),
            },
            {
              label: 'Work with records',
              slug: 'guides/records',
              translations: polish('Praca z rekordami'),
            },
            {
              label: 'CSV import and export',
              slug: 'guides/csv-import-export',
              translations: polish('Import i eksport CSV'),
            },
            {
              label: 'Contexts',
              slug: 'guides/contexts',
              translations: polish('Konteksty'),
            },
            {
              label: 'Publishing',
              slug: 'guides/publishing',
              translations: polish('Publikacja'),
            },
            {
              label: 'Agents and approvals',
              slug: 'guides/agents',
              translations: polish('Agenci i zatwierdzenia'),
            },
            {
              label: 'Inbox and notifications',
              slug: 'guides/inbox',
              translations: polish('Powiadomienia'),
            },
          ],
        },
        {
          label: 'Build your catalog',
          translations: polish('Budowanie katalogu'),
          items: [
            {
              label: 'Model your catalog',
              slug: 'builders/modeling',
              translations: polish('Modelowanie katalogu'),
            },
            {
              label: 'Author a blueprint',
              slug: 'builders/blueprints',
              translations: polish('Tworzenie schematu'),
            },
            {
              label: 'Views and layouts',
              slug: 'builders/views',
              translations: polish('Widoki i układy'),
            },
            {
              label: 'Translate labels',
              slug: 'builders/translations',
              translations: polish('Tłumaczenie etykiet'),
            },
            {
              label: 'Validation',
              slug: 'builders/validation',
              translations: polish('Walidacja'),
            },
            {
              label: 'Revisions and migration',
              slug: 'builders/revisions',
              translations: polish('Wersje i migracja'),
            },
            {
              label: 'Data quality rules',
              slug: 'builders/rules',
              translations: polish('Reguły jakości danych'),
            },
            {
              label: 'Workflows',
              slug: 'builders/workflows',
              translations: polish('Przepływy pracy'),
            },
          ],
        },
        {
          label: 'Extensions',
          translations: polish('Rozszerzenia'),
          items: [
            {
              label: 'Install and manage',
              slug: 'builders/extensions',
              translations: polish('Instalacja i zarządzanie'),
            },
            {
              label: 'Build an extension',
              slug: 'extensions/build',
              translations: polish('Tworzenie rozszerzenia'),
            },
          ],
        },
        {
          label: 'Operate',
          translations: polish('Administracja'),
          items: [
            {
              label: 'Install solution packs',
              // Preserve the existing public URL while grouping this operator guide correctly.
              slug: 'builders/solution-packs',
              translations: polish('Instalacja pakietów rozwiązań'),
            },
            {
              label: 'Workspace administration',
              slug: 'operate/workspaces',
              translations: polish('Zarządzanie obszarem roboczym'),
            },
            {
              label: 'Deploy Attricat',
              slug: 'operate/deployment',
              translations: polish('Wdrożenie Attricat'),
            },
            {
              label: 'Monitoring',
              slug: 'operate/monitoring',
              translations: polish('Monitorowanie'),
            },
            {
              label: 'Backup and restore',
              slug: 'operate/backup',
              translations: polish('Kopie zapasowe i przywracanie'),
            },
          ],
        },
        {
          label: 'Reference',
          translations: polish('Dokumentacja techniczna'),
          items: [
            {
              label: 'Configuration',
              slug: 'reference/configuration',
              translations: polish('Konfiguracja'),
            },
            {
              label: 'Blueprint YAML',
              slug: 'reference/blueprint',
              translations: polish('Składnia YAML schematu'),
            },
            {
              label: 'Permissions',
              slug: 'reference/permissions',
              translations: polish('Uprawnienia'),
            },
            {
              label: 'CLI',
              slug: 'reference/cli',
              translations: polish('CLI'),
            },
            {
              label: 'API',
              slug: 'reference/api',
              translations: polish('API'),
            },
            {
              label: 'Compatibility',
              slug: 'reference/compatibility',
              translations: polish('Zgodność'),
            },
            {
              label: 'Events',
              slug: 'reference/events',
              translations: polish('Zdarzenia'),
            },
          ],
        },
        ...openAPISidebarGroups,
      ],
    }),
  ],
});
