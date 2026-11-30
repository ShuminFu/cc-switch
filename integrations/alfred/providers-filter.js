// Alfred Script Filter for CC Switch (PL-04).
// Language: /usr/bin/osascript -l JavaScript, "with input as argv".
// Lists every provider of every app; Enter passes "app<TAB>provider-id" to
// the switch-provider.sh Run Script action.
ObjC.import("stdlib");

function cli() {
  const env = $.getenv("CC_SWITCH_CLI");
  if (env) return env;
  for (const dir of ["/opt/homebrew/bin", "/usr/local/bin", `${$.getenv("HOME")}/.local/bin`]) {
    const path = `${dir}/cc-switch-cli`;
    if ($.NSFileManager.defaultManager.isExecutableFileAtPath(path)) return path;
  }
  return "cc-switch-cli";
}

function quote(s) {
  return `'${String(s).replace(/'/g, "'\\''")}'`;
}

function run(argv) {
  const query = (argv[0] || "").toLowerCase();
  const app = Application.currentApplication();
  app.includeStandardAdditions = true;
  let groups;
  try {
    groups = JSON.parse(app.doShellScript(`${quote(cli())} --json list`));
  } catch (e) {
    return JSON.stringify({
      items: [{ title: "cc-switch-cli failed", subtitle: String(e), valid: false }],
    });
  }
  const items = [];
  for (const group of groups) {
    for (const p of group.providers) {
      const text = `${group.app} ${p.name}`.toLowerCase();
      if (query && !text.includes(query)) continue;
      items.push({
        uid: `${group.app}:${p.id}`,
        title: `${p.current ? "* " : ""}${p.name}`,
        subtitle: `${group.app}${p.current ? " (current)" : ""}`,
        arg: `${group.app}\t${p.id}`,
        valid: !p.current,
      });
    }
  }
  return JSON.stringify({ items });
}
