# FIX-05 manual QA: switches never block the window

FIX-05 moved provider switches, profile applies, tray Auto mode and deep-link
provider imports off the main thread (async commands / `tauri::async_runtime::spawn`
instead of `futures::executor::block_on`). A switch waits for the per-app
switch lock, which a proxy config update or restart can hold for several
seconds. Before FIX-05 that wait ran on the main thread and froze the window
and the tray; after it, only the switch itself waits.

Run this script on a release build (`pnpm tauri build`, or `pnpm tauri dev`
for a quicker check) on each desktop OS before closing the ticket.

## Setup

1. Quit CC Switch. Back up `~/.cc-switch/` (the database) and the live
   configs you care about (`~/.claude/settings.json`, `~/.codex/`).
2. Start CC Switch. Under **Claude**, create (or keep) at least three
   providers, for example `A`, `B` and `C`, with distinct base URLs. Fake URLs
   are fine because nothing has to answer.
3. Settings → Proxy: turn the local proxy on and turn on **takeover** for
   Claude. Add `A` and `B` to the failover queue (`A` = P1, `B` = P2).
4. Create two profiles (Projects): `P-A` (Claude → `A`) and `P-C`
   (Claude → `C`).
5. Keep the log open in a terminal:
   `tail -f ~/.cc-switch/logs/cc-switch.log`. The log lives at
   `<app config dir>/logs/cc-switch.log`, and the app config dir is
   `~/.cc-switch` unless you overrode it.

"Responsive" below means all of these, checked while the operation is in
progress:

- The main window can be dragged and resized, and its content repaints.
- Hovering list items still highlights them.
- The tray menu opens.
- The macOS beach ball or the Windows "Not responding" title never appears.

## Making the switch lock busy

Several checks need a switch to run while the lock is held. To get that:

- Settings → Proxy: change the **listen port** (for example 15721 → 15722)
  and click **Save**. With takeover on, this restarts the proxy server and
  rewrites the live config of every taken-over app under the switch lock.
- Do the step under test **within one second** of clicking Save. Typing a
  port that is in use (so the restart retries and fails) widens the window.

## 1. Tray: provider switch during proxy takeover

| Step                                                                         | Expected                                                                                                                                                                                           |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1.1 With takeover on, open the tray → Claude → click `B`.                    | Tray closes at once; within ~1 s the main window shows `B` as current; `~/.claude/settings.json` still points at the local proxy (hot switch, no live rewrite); log shows `切换到Claude供应商: B`. |
| 1.2 Start the port change (see above), then immediately tray → Claude → `C`. | Window and tray stay **responsive** while the restart runs. When the restart finishes, `C` becomes current (one `provider-switched` event; the list updates without reload). No error toast.       |
| 1.3 Click `A`, `B`, `A` in the tray in quick succession (under 1 s).         | Window stays responsive. Final current provider is the **last** one clicked (`A`). No duplicate toasts; the log shows no `panicked` or `Cannot block` lines.                                       |

## 2. Tray: Auto mode (failover)

| Step                                                                                                                             | Expected                                                                                                                                                                                                                                      |
| -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2.1 Tray → Claude → **Auto (Failover)**.                                                                                         | Returns immediately; the window stays responsive. The proxy is running, Claude takeover is on, auto failover is enabled, and the current provider becomes the queue's P1 (`A`). Log: `[Tray] Auto 模式：…`. The tray checkmark moves to Auto. |
| 2.2 Turn Auto off (pick a provider), empty the failover queue, set current = `C`, then tray → **Auto** again.                    | `C` is added to the queue as P1 and Auto turns on (no deadlock, no error).                                                                                                                                                                    |
| 2.3 With the proxy **stopped**, tray → **Auto** and, within one second, click the main window's provider list.                   | The proxy starts and takeover applies in the background while the window stays responsive.                                                                                                                                                    |
| 2.4 Make Auto fail: empty the queue and remove the current provider (or use a DB with no Claude provider), then tray → **Auto**. | The click returns at once. The log shows `切换Claude Auto模式失败: …` (`故障转移队列为空…`). The window stays usable and nothing half-applied remains: no takeover, and the proxy keeps its previous state.                                   |

## 3. Tray: profile apply during proxy takeover

| Step                                                                                                                          | Expected                                                                                                      |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| 3.1 Tray → Projects → `P-C`.                                                                                                  | Window responsive. Claude's current provider becomes `C`, and the profile shows as active in the main window. |
| 3.2 Start the port change, then immediately tray → Projects → `P-A`.                                                          | Window stays **responsive** during the restart. `P-A` applies after the restart (current = `A`).              |
| 3.3 Apply a profile that turns the proxy off (one whose apps are not taken over, if your profiles advise stopping the proxy). | The proxy stops after the apply; the log shows no `托盘切换项目后停止代理服务失败` line.                      |

## 4. Main window switch during a restart

| Step                                                                                               | Expected                                                                                                             |
| -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| 4.1 Start the port change, then immediately click **Enable** on another provider in the main list. | The button shows its pending state; the rest of the window stays responsive; the switch completes after the restart. |

## 5. Deep-link provider import

Use links such as:

```
ccswitch://v1/import?resource=provider&app=claude&name=DL%20Test&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-test&enabled=true
```

Open them from a terminal: `open '<link>'` on macOS, `xdg-open '<link>'` on
Linux, `start "" "<link>"` in Windows cmd.

| Step                                                                                                                           | Expected                                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 5.1 With CC Switch running and takeover on, open the link.                                                                     | The window comes to the front with the import confirmation dialog. **Import** adds `DL Test`. Because `enabled=true` it becomes current, as a hot switch through the proxy (the live config still points at the proxy). Success toast. |
| 5.2 Start the port change, then within a second open the link again with `name=DL%20Test%202` and click **Import** right away. | The dialog's button shows progress; the window stays **responsive**; the import completes after the restart.                                                                                                                           |
| 5.3 Quit CC Switch, then open a link (cold start).                                                                             | The app starts, shows the confirmation, and imports. The first window paint is not delayed by the import.                                                                                                                              |
| 5.4 Open a link with `enabled=false`.                                                                                          | The provider is added but the current provider is unchanged.                                                                                                                                                                           |

## 6. Static check

```
rg -n "executor::block_on" src-tauri/src
```

Every remaining hit is in test code, or in a path that never runs on the
main thread (see the comment at each site). Record the count in the PR.

## Clean-up

Turn takeover off (Settings → Proxy), which restores the live configs. Then
restore the backup from Setup step 1 if needed.
