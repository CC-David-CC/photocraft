# PhotoCraft MCP offline review

This branch publishes a previously private review snapshot. The original [handoff notes](kit/README.md) and checksums are retained for provenance. Their distribution note describes the original handoff. The code at the branch root is the PhotoCraft base. The proposed changes and synthetic tests live in the five patch and bundle pairs under [kit](kit/).

[Tool matrix](kit/tools.csv) · [Browser schemas](kit/mcp-tools.json) · [Pinned revisions](kit/revisions.tsv)

| Surface | Distinct functions |
| --- | ---: |
| Headless | 20 |
| Linked native window | 21 |
| Native union | 26 |
| Browser candidate including flip_copy | 27 |

## Verify from a fresh checkout

Run `bash offline-review/replay.sh` from the repository root. Use Bash, Python 3, sha256sum, network access to GitHub and Git with SHA-256 repository support. The script downloads five pinned base commits into temporary bare repositories. The shallow variant of the original verifier carries Git's shallow boundaries into the scratch repositories. It checks the manifest, reconstructs each patch and bundle, verifies tree identities and parent pins, then compares tool names and counts. Temporary repositories are removed on exit.

This check verifies source consistency. It does not build editors, run UI suites, enable gateway functions or deploy changes. Read the original notes for previous suite results, outstanding WebAssembly lint diagnostics and remaining live tests. Use the exact bases for replay. Later QCodex or viewer changes need separate integration checks.

## Newer integration branches

Each linked branch includes its original kit commit. The pins in the WebOS parent identify the exact runtime revisions. Some app branches have later documentation updates. The historical kit predates wider [signed browser tests](https://github.com/CC-David-CC/WebOS/blob/webos/photocraft-179-guest/docs/browser-qcodex-tools.md).

[PhotoCraft](https://github.com/CC-David-CC/photocraft/tree/webos/photocraft-native-mcp) · [WebOS QCodex](https://github.com/CC-David-CC/webos-qcodex/tree/webos/photocraft-179-guest) · [Desktop](https://github.com/CC-David-CC/desktop/tree/webos/photocraft-native-mcp) · [Files](https://github.com/CC-David-CC/files/tree/webos/photocraft-native-mcp) · [WebOS](https://github.com/CC-David-CC/WebOS/tree/webos/photocraft-179-guest)
