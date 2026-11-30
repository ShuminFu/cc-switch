# Deep links (`ccswitch://`)

Parser: `src-tauri/src/deeplink/parser.rs` (`ccswitch://v1/import?resource=provider|prompt|mcp|skill|profile&...`). The UI always shows a confirmation dialog (`DeepLinkImportDialog`) before anything is imported.

## Signed links (SR-03)

Any web page can open a `ccswitch://` link, so teams can sign the links they distribute. A link may carry a `sig` parameter: the base64 (standard or URL-safe) of a [minisign](https://jedisct1.github.io/minisign/) signature file over the link's canonical message:

```text
ccswitch-deeplink-v1
<host><path>          (v1/import)
<key>=<value>         every other query parameter, percent-decoded,
...                   sorted by key then value, one per line
```

Parameter order and percent-encoding do not matter, so a link stays valid when a browser or OS re-encodes it.

| Link | Result |
|---|---|
| no `sig` | imported after confirmation; the dialog shows an "unsigned" warning |
| signed by a key that is not trusted | same as unsigned ("signed, but not by a key you trust") |
| signed by a trusted key, content unchanged | dialog shows a "Signed by a trusted key" badge (key id in the tooltip) |
| signed by a trusted key, content changed / malformed or duplicate `sig` | rejected with `deeplink.signature_invalid` (`deeplink-error` event) |

Trusted keys are the `trustedDeeplinkKeys` setting (Settings → Advanced → Data, one key per line: the `RW...` line of a `.pub` file, the whole file, or its base64 as printed by `tauri signer generate`) plus the public keys of the user's team subscriptions (TS-03).

### Signing a link

```bash
minisign -G -p team.pub -s team.key                   # once; share team.pub
node scripts/sign-deeplink.mjs message "$LINK" > message.txt
minisign -S -s team.key -m message.txt                # writes message.txt.minisig
node scripts/sign-deeplink.mjs attach "$LINK" message.txt.minisig
```

Tests: `deeplink::signature::tests` (a minimal minisign signer built on `ring` + `blake2` produces real signatures) and `deeplink::tests::signed_deeplink_is_verified_and_tampered_one_rejected`.
