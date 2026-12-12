import { ExternalLinkIcon, MailIcon, PhoneIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { smallIconSize } from '../../../components/iconSizes';
import type {
  ValueEditorProps,
  ValueRenderer,
} from '../components/componentTypes';
import { emailHref, validateEmail } from './email';
import { phoneHref } from './phone';
import { LinkedTextValue, TextControlEditor } from './TextControl';
import { safeUrl, validateUrl } from './url';

/*
 * Text that opens something: an email address, a web address or a phone
 * number. Each edits as a single-line input and displays as a link.
 */

export const EmailEditor = (props: ValueEditorProps) => {
  const { t } = useTranslation();
  return (
    <TextControlEditor
      {...props}
      type="email"
      validate={validateEmail}
      link={{
        href: emailHref,
        label: (address) => t('views.emailTo', { address }),
        icon: <MailIcon size={smallIconSize} />,
      }}
    />
  );
};

export const UrlEditor = (props: ValueEditorProps) => {
  const { t } = useTranslation();
  return (
    <TextControlEditor
      {...props}
      type="url"
      validate={validateUrl}
      link={{
        href: safeUrl,
        label: (url) => t('views.urlOpenNewTab', { url }),
        icon: <ExternalLinkIcon size={smallIconSize} />,
        newTab: true,
      }}
    />
  );
};

export const PhoneEditor = (props: ValueEditorProps) => {
  const { t } = useTranslation();
  return (
    <TextControlEditor
      {...props}
      type="tel"
      leftToRight
      defaultHelperText={t('views.phoneHelp')}
      link={{
        href: phoneHref,
        label: (number) => t('views.callPhone', { number }),
        icon: <PhoneIcon size={smallIconSize} />,
      }}
    />
  );
};

export const EmailValue: ValueRenderer = ({ value }) => (
  <LinkedTextValue value={value} href={emailHref} />
);

export const UrlValue: ValueRenderer = ({ value }) => {
  const { t } = useTranslation();
  return (
    <LinkedTextValue
      value={value}
      href={safeUrl}
      linkProps={(url) => ({
        target: '_blank',
        rel: 'noopener noreferrer',
        'aria-label': t('views.urlOpenNewTab', { url }),
      })}
    />
  );
};

export const PhoneValue: ValueRenderer = ({ value }) => {
  const { t } = useTranslation();
  return (
    <LinkedTextValue
      value={value}
      href={phoneHref}
      leftToRight
      linkProps={(number) => ({
        'aria-label': t('views.callPhone', { number }),
      })}
    />
  );
};
