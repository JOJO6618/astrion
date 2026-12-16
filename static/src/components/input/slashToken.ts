// A rich editor supplies the current line and its absolute document offset.
// A textarea supplies the text before its caret, whose length is already absolute.
export function slashToken(before: string, end = before.length) {
  const match = /(^|[ \n])(\/{1,2})([^\s/]*)$/.exec(before);
  if (!match) return null;
  const [, , slashes, query] = match;
  return {
    start: end - query.length - slashes.length,
    end,
    query,
    doubleSlash: slashes.length === 2
  };
}

export type SlashToken = NonNullable<ReturnType<typeof slashToken>>;
