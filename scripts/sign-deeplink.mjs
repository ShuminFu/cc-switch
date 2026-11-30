#!/usr/bin/env node
// SR-03: helper for signed ccswitch:// links.
//
//   node scripts/sign-deeplink.mjs message "<ccswitch://... link>" > message.txt
//   minisign -S -s team.key -m message.txt          # writes message.txt.minisig
//   node scripts/sign-deeplink.mjs attach "<link>" message.txt.minisig
//
// `message` prints the canonical message the signature covers (see
// src-tauri/src/deeplink/signature.rs); `attach` appends the `sig` parameter.

import { readFileSync } from "node:fs";

function canonicalMessage(link) {
  const url = new URL(link);
  if (url.protocol !== "ccswitch:") {
    throw new Error("not a ccswitch:// link");
  }
  const pairs = [...url.searchParams.entries()].filter(([k]) => k !== "sig");
  pairs.sort(([ak, av], [bk, bv]) =>
    ak === bk ? (av < bv ? -1 : av > bv ? 1 : 0) : ak < bk ? -1 : 1,
  );
  let out = `ccswitch-deeplink-v1\n${url.host}${url.pathname}\n`;
  for (const [k, v] of pairs) out += `${k}=${v}\n`;
  return out;
}

const [command, link, sigFile] = process.argv.slice(2);
if (command === "message" && link) {
  process.stdout.write(canonicalMessage(link));
} else if (command === "attach" && link && sigFile) {
  const sig = Buffer.from(readFileSync(sigFile)).toString("base64url");
  const sep = link.includes("?") ? "&" : "?";
  process.stdout.write(`${link}${sep}sig=${sig}\n`);
} else {
  process.stderr.write(
    "usage: sign-deeplink.mjs message <link> | attach <link> <file.minisig>\n",
  );
  process.exit(2);
}
