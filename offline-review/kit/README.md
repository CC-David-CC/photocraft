# PhotoCraft MCP for desktop and the account viewer

This private review kit builds on the browser QCodex 0.179 source. It is separate from the narrow saved-goal release. The included files contain source, synthetic tests, pins, tool schemas and counts. They contain no compiled app, live transcripts, user documents or service credentials. Keep these refs private pending a separate release decision.

## Reconstruct and check

Supply five local Git repositories named `photocraft`, `files`, `desktop`, `webos-qcodex` and `WebOS` in one directory. Each repository must contain the corresponding base from `revisions.tsv`. QCodex uses Git SHA-256. The other four use Git SHA-1. Check the SHA-256 of the manifest against the delivered receipt, then run the following in this directory.

```sh
sha256sum -c SHA256SUMS
python3 -IB verify.py /path/to/private/base-repositories
```

The verifier unpacks each bundle and replays the matching source patch in a separate temporary Git object store. It checks every resulting tree, the parent gitlinks, the QCodex pin and the tool inventory. It leaves the source repositories as they were. Use the bundles to retain commit identities. The patches are an alternate way to inspect or reconstruct the same trees. The existing runtime is unchanged. See `unchanged.txt`.

## What was exercised

- The real Linux QCodex 0.179 app server called all 20 PhotoCraft tools available headlessly and all 21 through an isolated Xvfb window. There are 26 distinct native names. The CPU renderer's initial notice blocked premature editing as expected.
- The private Chromium test used the real WebAssembly editor, account viewer adapter, Files interface, desktop link and QCodex guest command with synthetic model responses. It exercised the 26 native names and the existing WebOS `flip_copy` tool. See `tools.csv` for availability and `mcp-tools.json` for the browser argument contracts. Browser authority is intentionally limited to a linked window, scoped Files and supported formats.
- QCodex 0.179 on ARM64 under QEMU declared all 27 functions in the same `mcp__photocraft` namespace to an offline receiver. The declaration SHA-256 was `779fd68bd2d526de6041a3c80dd6ab4ff0b7e9f73d3c3969bf6c63b79c33cac6`. The packaged schema SHA-256 was `0c4cc65258a3a51704174acb4f4312abdabe384e2a99556ec11a002d8f4da8b8`. These are different representations.
- The synthetic RGB comparison produced `27ae5474fcccbf3ab65ca19f02b5424ea793f4600ccc499c7d9446a4592282ef` in both native modes and the browser. Browser checks included editor screenshot and flattened preview, a stroke, keyboard undo, stale edit refusal, inspection and redo, replacement by layer identity, data sets, layer export, save and reopen, clean and dirty close, refusal to overwrite a destination, unchanged source pixels and cancellation of an active 2048 by 2048 placement without an edit.
- The packaging check used real development WASM with a synthetic Trunk envelope and `--skip-build`. The ZIP matched the native CLI catalog. The browser and signed relay checks rejected a single extra byte. Use the production build and receipt process before promoting.
- Separate review coverage included 478 Node and 89 Python checks. The temporary source combination of PhotoCraft QCodex `7e7930a8` and saved goals `4a06dcb0` produced tree `b7757635e255fa26153b1a9b87a56ade7ee6af4b6d661f237176f4cbf65ab3dd`, with 485 Node and 106 Python checks on disposable PostgreSQL 16. The kit contains only the PhotoCraft branch on the shared guest base. Recheck later peer changes independently.

## Boundaries

This integration uses the existing WebOS host interfaces in JavaScript and keeps image work in the native Rust editor. Human and agent share the current selection, canvas and undo history. No independent pointer or separate undo queue was added for PhotoCraft. The word processor, spreadsheet, slide and PDF apps retain their existing behavior. A command batch can complete some steps before another fails. Inspect the current document before retrying.

For the assembly procedure, edge cases and commands see `WebOS/docs/photocraft-account-mcp.md` and `photocraft/webos/README.md` in the reconstructed sources. A production browser session, a physical phone, a combined 0.179 signed deployment and real inference for this editor still require qualification. No public activation or repository push is included.

## Rust check results for the source handoff

Layer rules, panel commands and strict native Clippy passed for the changed native crates. The targeted Rust checks passed 115 control and save tests, 137 automation integration tests and 91 CLI integration tests. Default web Clippy completed with the same diagnostic set as the unmodified base. Strict WebAssembly Clippy remains red. An isolated replay of commit `7407cb77` produced identical diagnostics in the font, format, GPU, paint and plugin dependencies and three unused imports in `preset_bridge.rs` when linting just the web crate. The change leaves those files untouched. No lint was suppressed. The additional full UI and automation suite has its own status in the coordination notes.
