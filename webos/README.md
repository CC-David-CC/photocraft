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

## Browser graphics checks on 20 December 2026

The optimized web build from `07b7ae10` worked with hardware graphics and with software rendering in these tests. A dedicated GPU was optional for the tasks below. Software was slower on this machine.

| Browser on Linux | Desktop at 1320 px | Touch emulation at 390 px |
|---|---|---|
| Chromium 141, NVIDIA GTX 1060, WebGL 2 | Passed | Passed |
| Chromium 159, Intel UHD 620, hardware WebGPU available | Passed | Passed |
| Chromium 159, SwiftShader software rendering | Passed | Passed |

All six runs exercised 27 linked tools. Each included 80 command attempts covering successful operations and expected refusals. The checks built a layered drawing, exported a mirror copy and individual layers, saved data sets, reopened the project and cancelled a running placement. An independent reader checked the project archive, layer pixels, embedded images, exported PNGs, CSV and write receipts. Decoded image pixels agreed across the six runs. File bytes can vary between exports.

A separate test used the pointer to draw while an agent had the document open. The next outdated edit was rejected. After undo, redo, save and reopen, both the 438 painted pixels and the 224 orange pixels from the agent edit were present.

Two more runs replaced a file with a different file containing identical bytes, before and during save. Both refused to overwrite it and retained the open draft. A workspace change also preserved the link, and a simulated account retirement ended access.

The tests ran the packaged WebOS wrapper and the optimized browser engine locally. They used a scripted tool provider and simulated account storage. Physical phones, paid model behavior and persistent account storage on ksu.codes still need separate verification. The web package used the bundled Inter and JetBrains fonts. These results do not establish coverage for optional CJK fonts.
