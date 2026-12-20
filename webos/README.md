# PhotoCraft tools in WebOS

PhotoCraft has two native MCP modes. A headless process works on documents and exports. A connected window can also show the actual editor, choose a tool and draw a stroke. WebOS uses the native editor in WebAssembly. A linked browser window owns one live document. It shares the human's current selection, zoom, undo and redo history. Inspect it again if the user changes a layer or the document.

## Build the registry

Build the CLI and web app from the same checkout. In a configured PhotoCraft build environment run

```sh
cargo build --locked --release -p photocraft-cli
export PHOTOCRAFT_WEB_MCP_CLI="$PWD/target/release/photocraft-cli"
bash packaging/web/package.sh
```

If you use a custom Cargo target directory, use that executable's absolute path. The packaging hook collects `tools/list` in both modes with a separate temporary home and read/write roots. It never attaches to an open editor. The WebOS package contains `mcp-tools.json` beside `index.html`. Standard static builds can omit the CLI. To check registry generation on its own, run

```sh
python3 -IB webos/catalog.py "$PHOTOCRAFT_WEB_MCP_CLI" "$OUTPUT_DIR"
```

The generator takes the union by native name, rejects disagreements between modes, and applies the linked account's parameter limits. Classify new native tools here before exposing them in WebOS. This keeps account Files operations within the original editor's authority. The only browser addition, `flip_copy`, lives in the same registry. The surrounding viewer and the signed QCodex relay must use the same catalog digest.

## Use a linked editor

Open a saved `.pcraft` project or create a new canvas before inspecting or editing. Use the selected document at index 0. Files operations take exact paths below `/workspace/`. A save can update the selected revision. A copy or export requires an unused destination. A confirmed project save ends the editor link. Reopen before issuing edits to that saved document. A dirty window cannot be silently closed.

- `doc_inspect` reads layer IDs and history. `command_list` returns the supported parameters. Only a single explicitly requested history action can undo or redo a shared edit.
- `ui_screenshot` returns the linked editor with its controls. `render_preview` returns the flattened image. Neither captures another app or the surrounding desktop.
- `ui_pointer` takes a complete stroke in image coordinates. Use down, optional moves and up. The editor accepts up to 128 events.
- Place or replace a smart object with a PNG. For an asynchronous placement use `command_run` with `file.placeEmbedded` and `wait=false`. The link can cancel only its own job.
- A batch runs ordered synchronous edits. Earlier successful edits can remain if a later step fails. Read the document before retrying anything.

The account adapter uses scoped Files, revision checks and captured render results. It does not provide general filesystem access, arbitrary control calls, a second independent pointer, or separate human and agent histories.
