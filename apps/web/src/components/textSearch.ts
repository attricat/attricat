/** What typed filter text is compared as: trimmed and in lower case. */
export const searchNeedle = (text: string) => text.trim().toLocaleLowerCase();

/** Whether `text` contains `needle`, a value `searchNeedle` returned. */
export const containsNeedle = (text: string, needle: string) =>
  text.toLocaleLowerCase().includes(needle);
