-- Display preferences of the account, next to `time_zone`. NULL follows the
-- installation default or the browser. The API validates the values; the
-- database only rejects ones no release could have written.
ALTER TABLE users
    ADD COLUMN language TEXT CHECK (language <> ''),
    ADD COLUMN color_mode TEXT CHECK (color_mode IN ('light', 'dark')),
    ADD COLUMN format_locale TEXT CHECK (format_locale <> '');
