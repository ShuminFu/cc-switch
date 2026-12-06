/**
 * Formats a usage-query script with Prettier.
 *
 * Prettier and its babel/estree plugins are loaded on demand so they stay out
 * of the startup bundle; only the "Format" action of the usage script editor
 * needs them.
 */
export async function formatUsageScript(code: string): Promise<string> {
  const [prettier, babel, estree] = await Promise.all([
    import("prettier/standalone"),
    import("prettier/plugins/babel"),
    import("prettier/plugins/estree"),
  ]);

  const formatted = await prettier.format(code, {
    parser: "babel",
    // prettier/plugins/estree.d.ts declares no exports, so its namespace
    // type does not match `Plugin` even though the runtime module does.
    plugins: [babel, estree as any],
    semi: true,
    singleQuote: false,
    tabWidth: 2,
    printWidth: 80,
  });

  return formatted.trim();
}
