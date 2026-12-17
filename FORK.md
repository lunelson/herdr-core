# Fork notes (herdr-core)

This file lives only on the `fork` branch of lunelson/herdr-core. Never commit it to `master` or a PR branch, and leave it out when cherry-picking patches for upstream. Read it with `AGENTS.md`: it adds to those rules and never replaces them. Machine-specific notes (what is installed where, and when) go in the gitignored `AGENTS.local.md`.

## What the fork is

A machine running the fork has a core (`~/.local/share/herdr-core/current` → `active/Herdr Core.app`, linked as `~/.local/bin/hc` and `herdr-core`) built from this checkout's `fork` branch, not an official release. It's installed with `just install` (`scripts/install-local.sh`), which signs it with the local `Herdr Local Dev` code-signing certificate in the login keychain when present (`Authority=Herdr Local Dev`, no team ID; falls back to ad hoc `Signature=adhoc`), not with Herdr's Developer ID. Signing with a persistent local certificate keeps the macOS Designated Requirement pinned to the certificate hash instead of a per-build `cdhash`, so TCC permissions (Full Disk Access, folder grants) survive rebuilds and draining holders. It reports the same version as the upstream release it is based on.

It's paired with a fork build of the app from the sibling checkout `../herdr-app` (branch `fork`, installed at `/Applications/Herdr.app`, with no official app copy while on the fork). See `../herdr-app/FORK.md`, which has the shared routine for both. Some patches need both halves.

## Branches

- `fork`: the latest upstream release tag plus the patches below and this file, each its own commit. It tracks `origin/fork` on lunelson/herdr-core; it is rebased onto a release tag (`v*`) by naming it explicitly, never onto `upstream/master`, so every build sits on code upstream released. Until the first release after v0.1.23 it still sits on an untagged `upstream/master` commit (`v0.1.23-37-g74d904e`). The primary Mac builds it for both Macs. Never open a PR from it.
- PR branches (e.g. `fix/display-palette`): cut from `upstream/master`, carrying one patch each. Upstream work happens on branches like these, never on `fork`.
- `master`: tracks upstream; keep it untouched.

Remotes: `origin` is lunelson/herdr-core, `upstream` is herdrdev/herdr-core. Every local branch is pushed to `origin` and tracks it, PR branches too, whether or not their PR is open (`git push -u origin <branch>`).

## Patches carried on `fork`

| Patch | Upstream | Status |
|---|---|---|
| `fix: answer palette queries with the viewer's theme colors (#827)` and `fix: keep the palette when a viewer's display facts change (#827)`: display facts accept `palette`, so programs asking for ANSI colors (OSC 4) get the theme's colors, not libghostty's defaults | issue [herdrdev/herdr-app#827](https://github.com/herdrdev/herdr-app/issues/827); PR [herdrdev/herdr-core#402](https://github.com/herdrdev/herdr-core/pull/402) (`fix/display-palette`) | PR opened 2026-11-24 |
| `feat(macos): sign local fork builds with Herdr Local Dev certificate`: `scripts/mac-sign` signs local builds with the `Herdr Local Dev` identity (falling back to `-`), and `macos_bundle::verify` accepts it for local installs, keeping macOS TCC requirements stable across rebuilds and draining holders | none (fork-only) | on `fork` only |
| `feat: add terminal.restart (hc restart) for in-place OSC 7577 restart`: adds explicit in-place restart of a live terminal's program via its OSC 7577 resume record, keeping terminal identity, `restart_env`, and `die_with_parent` children intact | issue [herdrdev/herdr-core#605](https://github.com/herdrdev/herdr-core/issues/605); PR branch `feat/terminal-restart` (PR on hold until the issue is answered) | on `fork` & `origin/feat/terminal-restart` |
| `feat: guard sends on idle or done with --if settled`: `hc send --if settled` types only if the terminal is `idle` or `done` right before typing; otherwise nothing is typed and it fails with `status_mismatch` (a `blocked` program is refused this way even with `--force`) | none yet; local PR-ready branch `feat/send-if-settled` (`4dfa5dd`, cut from `upstream/master`) | No PR. Integrated on `fork-hc-substrate` (`37aef89`), also on `fork` |
| `fix: evict the oldest status update and keep final errors in exit notes`: over the OSC 7501 record limit, the record updated longest ago is dropped (not the first by id), and a program's final exit note keeps the error it ended on (`exited (exit 1; error: …)`) | none yet; local PR-ready branch `fix/osc7501-lru-and-exit-note` (`5014842`, cut from `upstream/master`) | No PR. Integrated on `fork-hc-substrate` (`40ea746`, its unit test adapted to typed end reasons), also on `fork` |
| `feat: add terminal.reparent to hand a live terminal to another parent` | `fix/terminal-reparent` (`8cb3e37`) was cut from `fork` and needs a fresh branch from `upstream/master` for a PR | On `fork`. Foldr uses the `terminal.reparent` RPC to transfer live subagents and watchers to a successor on the same core. Exit notes and `die_with_parent` follow the new parent. |
| `build(macos): support paired fork installs` | fork only | Pass `--prebuilt` to `scripts/install-local.sh` to install the packaged binary and restart the core without Cargo. |

Update this table when a patch is added, lands upstream, or is dropped.

## Paired builds

For binary installs use [lunelson/herdr-builds](https://github.com/lunelson/herdr-builds) (private). The primary Mac maintains both `fork` branches. After rebasing, testing and pushing both, run `./herdr-builds/herdr-publish` from their parent directory. Publishing leaves the running app and core alone. The local reinstall steps below are only for updating the primary Mac itself.

On a receiving Apple Silicon Mac, use `herdr-upgrade` for the latest pair or `herdr-upgrade <fork-tag>` for an older pair. No source checkouts are needed. This restarts the core, so ask the owner before running it. Reopen the app afterwards. Keep only the fork app installed and use the same local signing identity on each successive install on that Mac. The installed manifest is in `~/.local/share/herdr-core/fork.json`.

## Building

Builds need Zig 0.16 (`crates/ghostty-sys` builds libghostty-vt from `vendor/ghostty`), installed globally through mise (`~/.config/mise/config.toml`: `zig@0.16.0`). Inside hc terminals the `just` mise shim may find no version, so call the script directly or use the full path to `just`.

## Updating `fork` when upstream moves

Move `fork` only when upstream tags a release; commits on `upstream/master` past the latest tag wait for the next one.

1. `git fetch upstream --tags`, then `tag=$(git describe --tags --abbrev=0 --match 'v*' upstream/master)`. If `git log --oneline "$(git merge-base fork upstream/master)..$tag"` is empty, there is no new release to move to.
2. `git switch fork && git rebase --onto "$tag" "$(git merge-base fork upstream/master)"`. The `--onto` form is right whether the old base is behind the tag or ahead of it; a plain `git rebase "$tag"` from a base ahead of the tag would replay untagged upstream commits as fork commits.
3. Carried patches are written on PR branches cut from `upstream/master`, which can be ahead of the tag. When a patch conflicts with upstream code the tag doesn't have yet, resolve on the release's side and keep only the patch's own change, then regenerate what the tests check (`HC_UPDATE_SCHEMA=1 cargo test --locked -p herdr-core --test m0` for `schema/hc.openrpc.json`). The next tag brings that code back, so the same spots can conflict again the other way: the patch's PR branch shows its `upstream/master` shape.
4. If a carried patch has landed upstream, it was squash-merged, so it won't match: the rebase stops with conflicts or empty commits. Drop the carried commit (`git rebase --skip`, or `git rebase -i` and delete it) and update the table above.
5. Run `cargo test --locked`. The whole suite, not just the files the conflicts touched: a resolution can leave a generated file such as the schema stale, and only its own test notices.
6. Reinstall: `sh scripts/install-local.sh`. This restarts the user's real core. Running terminals are kept, but ask the user first. Check: `hc --version` reports the new upstream version, `codesign -dvv "$(readlink -f ~/.local/bin/hc)"` says `Authority=Herdr Local Dev` (or `Signature=adhoc` if no local cert exists), and `codesign -d -r - ~/.local/share/herdr-core/active/Herdr\ Core.app` pins `certificate leaf = H"..."` (no `cdhash`).
7. Then update the app fork, which carries the other half of the patch (`../herdr-app/FORK.md`: core first, then app, and the checks for both).
8. `git push --force-with-lease origin fork`. After a rebase, `fork` and `origin/fork` have diverged on purpose: don't `git pull`, which would merge the old history back in.

To carry an upstream fix before it is released, cherry-pick it onto `fork` (`git cherry-pick -x <sha>`) and add it to the table above as a carried patch; the rebase onto the release that includes it drops it as empty.

PR branches stay on `upstream/master`: rebase them there and push them (`git push --force-with-lease origin <branch>`).

## Going back to the official core

Once upstream releases the fix (a version newer than the fork build reports), `hc update` installs the official, Developer ID-signed bundle and restarts the core. While the versions are equal, `hc update` reports the local build as current and doesn't replace it. Do the app's return steps at the same time (`../herdr-app/FORK.md`). Then delete that machine's `AGENTS.local.md` or mark it retired; once no machine uses the fork, delete the `fork` branch.

## Caveats

- Because the signature uses the local `Herdr Local Dev` cert (not Herdr's Developer ID), macOS treats the fork as a different program from the official core when switching to or from official releases. Grants survive fork rebuilds as long as the same `Herdr Local Dev` certificate stays in the login keychain and no older ad-hoc/official draining holders remain.
- An official Herdr app replaces this core: the first start after it installs one of its own updates runs `hc update`. That's why no official app copy is kept while on the fork (`../herdr-app/FORK.md`); don't install it until going back.
