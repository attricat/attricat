---
title: CSV import and export
description: Create and update records from a spreadsheet, and export records in the same format.
---

You can create and update a blueprint's records from a CSV file, and export them to a CSV file that imports back unchanged. Both start from the Explorer: select a blueprint and open its **Actions** menu.

The [CSV Import & Export extension](/builders/extensions/#extensions-every-workspace-gets) does the work. Attricat installs it in every workspace. If the menu has no CSV entries, an administrator has disabled or removed it, or the deployment doesn't install default extensions.

## Export records

**Export to CSV** saves every record the current search finds, with its filters, facets, query and sort, up to 50,000 records. Narrow the search if it finds more. To save only some records, select them and choose **Export to CSV** in the selection's **Actions** menu; it isn't offered while the selected records follow different revisions of their blueprint. The file is written in the background and downloads when it is ready.

The file has one column per attribute, headed by the attribute's code. A column headed `code@context`, such as `name@pl`, holds the values a context has of its own; it appears only for contexts that have such values. Inherited values are not repeated.

- Numbers use a dot for decimals, dates are `YYYY-MM-DD`, and booleans are `true` or `false`.
- A choice holds its option code.
- A relationship names each linked record by its unique key when its blueprint has one, otherwise by its label. Several linked records are on separate lines of the same cell, sorted by name.
- Text starting with `=`, `+`, `-` or `@` gets a leading `'`, so a spreadsheet does not run it as a formula. Import removes it again.
- Files, owned records, generated values and balances are not exported; they cannot be imported either.

The file is UTF-8 with a byte order mark, so spreadsheets read accented characters correctly. Columns are separated by semicolons when your number format uses a decimal comma, as Polish does, and by commas otherwise.

## Import a file

**Import from CSV** opens a dialog. An import can only create and update what your own access allows. You find your imports and their results later in **Profile → Extension runs**.

1. **Choose a file.** It must be UTF-8 text, at most 10 MB and 50,000 rows, with column names in the first row. Commas, semicolons and tabs all work, and quoted values may contain separators and line breaks. If your spreadsheet saved a file in another encoding, save it again as **CSV UTF-8**.
2. **Map columns.** Each column is matched to an attribute by its header: an attribute code, or an attribute name in any language of your lexicon, letter case and accents aside. A header like `name@pl` fills the `pl` context. Check the matches, choose an attribute where none was found, and set columns you do not need to **Don't import**.
3. **Existing records.** Choose **Only create new records**, or a unique key: rows whose key matches an existing record update it, and the others create records. The key's attributes need a column in the default context.
4. **Check rows.** Attricat checks every row with the same rules as creating a record by hand: value types, schemas, statuses, relationships, unique keys and rules. Nothing is written. The result says how many rows would create or update records and lists the first problems by row and column; **Download all problems** saves the whole list. Row numbers are the spreadsheet's, with the header as row 1.
5. **Import.** Rows with problems are skipped; every other row is written. The import runs in the background, so you can close the dialog, and a large file takes minutes. You can stop an import; records already written stay.

### Values

- Empty cells leave the value as it is. An import never clears a value.
- Numbers accept a decimal comma or dot and spaces between thousands, such as `1 234,5`.
- Dates accept `YYYY-MM-DD` and `DD.MM.YYYY`. Date-time values need a time zone offset, such as `2026-03-01T10:00:00+01:00`.
- Booleans accept `true`/`false`, `yes`/`no`, `tak`/`nie` and `1`/`0`.
- Choices accept the option code or its label.

### Linked records

A relationship column names linked records by label or by unique key; choose which on the mapping step. Put several on separate lines of the cell. A row fails when a name matches no record you can read, or more than one; matching by key avoids the second. Import linked records first: for example, import categories before the products that link to them.

## Limits

| Limit | Value |
| --- | --- |
| File size | 10 MB |
| Rows per file | 50,000 |
| Columns per file | 200 |
| Records per export | 50,000 |
