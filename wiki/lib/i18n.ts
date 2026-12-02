import { defineI18n } from 'fumadocs-core/i18n';
import { uiTranslations } from 'fumadocs-ui/i18n';

export const i18n = defineI18n({
  defaultLanguage: 'en',
  languages: ['en', 'fr'],
});

export const translations = i18n
  .translations()
  .extend(uiTranslations())
  .add({
    en: {
      displayName: 'English',
    },
    fr: {
      displayName: 'Français',
      'On this page(table of contents)': 'Sur cette page',
      'Copy Markdown(page actions)': 'Copier le Markdown',
      'Choose a language(language switcher)': 'Choisir une langue',
      'Search(search dialog)': 'Rechercher',
      'Search(search trigger)': 'Rechercher',
      'Open(page actions)': 'Ouvrir',
    },
  });
