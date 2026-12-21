# PhotoCraft in WebOS and browser QCodex 0.179

**21 December 2026 · Available on [ksu.codes](https://ksu.codes/).** Name PhotoCraft in your request. Browser QCodex offers 27 PhotoCraft functions, including 26 names from the app registry and a separate PNG copy operation. The signed runs used ARM64 QCodex 0.179.0 and Qwen4 on R730.

## What persisted in Files

| Signed request | Result after closing and reopening | Requests | CC | Seconds |
| --- | --- | ---: | ---: | ---: |
| Mirror a PNG on viewer `7780806335e7` | All 6,144 pixels were mirrored. The original stayed byte-identical. | 3 | 9,699 | 131 |
| Make a 96 × 64 canvas and add a layer on viewer `68b3a3382c01` | The `.pcraft` project retained Background and Cobalt. Its composite matched the exported PNG pixel for pixel. | 8 | 11,225 | 217 |

Both fresh browser checks used zero model requests. The copy run needed a correction to the test’s close-dialog check after the file had already been saved. We verified the same saved file without requesting another copy. Times cover the model turn and include waiting between calls. Usage varies by request.

An earlier attempt to start a canvas failed while requesting a WebGPU device. No save was confirmed. The [browser host](https://github.com/CC-David-CC/WebOS/blob/e83bc3cb1c8773a1fab2549524a351f76ed7b6c9/assembly/viewer/craft-account-native.mjs) now tries WebGL2 once for that failure before the editor opens its document. It leaves a running session alone. An isolated browser test forced the failure. The signed test separately verified the saved result.

Try this with unused names.

> In PhotoCraft create a white 96 by 64 canvas. Add a layer named Cobalt. Export /workspace/Documents/Proof.png and save the editable project as /workspace/Documents/Proof.pcraft. Tell me which files were confirmed.

## Mirror a picture and keep the layers

1. In PhotoCraft, choose **Open from device** and pick a small PNG with a recognizable feature on the left. This opens a separate project. To work on a saved project, open its `.pcraft` file from Files.
2. Choose **Image → Image Rotation → Flip Canvas Horizontal**. The narrow English menu calls it **Flip Horiz.** Check that the feature moved to the right. Try **Undo** and **Redo**.
3. Use **File → Export → Quick Export as PNG** with the default export preference. Use **File → Save As…** with a fresh `.pcraft` name to keep editable layers. Reopen the project from Files and check its Layers panel. Open the PNG separately and compare its dimensions and orientation.

For a copy in Files, start with no editor linked and give both filenames in one request. `/workspace/` means the signed-in Files drive.

> Flip /workspace/Pictures/Board.png horizontally and save as Mirror.png.

The copy operation opens its own project, compares mirrored pixels and verifies the new file in the source folder. The editable project still needs its own save. Use a still 8-bit RGB or RGBA PNG up to 16 MiB, 4,096 pixels per side and 4,194,304 pixels total. Embedded color profiles are limited to the editor’s recognized profile.

## Work on the same canvas

Choose **Apps → Open windows → Edit together** beside the intended project in QCodex. Check the linked filename above the terminal. Try this with a disposable project and unused destination names.

> Inspect our layers. Flip the canvas horizontally, show the preview, export /workspace/Pictures/Proof.png and save a new layered copy as /workspace/Pictures/Proof.pcraft. Leave the original alone.

You and QCodex share selection, view and history. Inspect again after a manual edit. Use a single explicit Undo or Redo after a fresh inspection. Earlier steps of a failed batch can remain. Check the canvas and Files before repeating any uncertain action. A confirmed project save ends the link. Reopen the saved copy before continuing.

## Browser MCP tools

The [catalog generator](../webos/catalog.py) combines 20 headless and 21 window tools into 26 distinct native names. WebOS adds `flip_copy`. Each name below belongs to `mcp__photocraft`, for example `mcp__photocraft__doc_inspect`.

| Task | Functions |
| --- | --- |
| Find and inspect the linked canvas | `session_list`, `agent_folders`, `doc_inspect`, `doc_select`, `ui_inspect`, `control_call` |
| Manage the project and composite | `doc_new`, `doc_open`, `doc_save`, `doc_export`, `doc_close` |
| Place images and manage data sets | `doc_place`, `doc_replace_smart_object`, `doc_import_data_sets`, `doc_export_data_sets`, `doc_export_layers` |
| Discover and apply edits | `command_list`, `command_run`, `command_batch`, `ui_menu_invoke`, `ui_set`, `ui_pointer` |
| Check output and placement jobs | `render_preview`, `ui_screenshot`, `jobs_list`, `jobs_cancel` |
| Mirror a separate PNG | `flip_copy` |

Use `doc_inspect` before edits. Document index 0 is the linked canvas. `control_call` only reads jobs, UI state or available commands. `ui_pointer` takes one complete stroke. `render_preview` shows the composite and `ui_screenshot` includes this editor’s controls.

## Build and evidence

[WebOS pins](https://github.com/CC-David-CC/WebOS/tree/12f69a08059add02c2d55c896c86af15d8858b2f) select PhotoCraft `07b7ae10`. The later `b1f6fc14` adds the graphics report only. Build the Rust CLI and WebAssembly editor from the same source. Follow the [registry build](../webos/README.md#build-the-registry) with Trunk, the wasm32 target and `PHOTOCRAFT_WEB_MCP_CLI`. Supply `--photocraft-site` to the viewer and match the packaged catalog digest to both [QCodex declarations](https://github.com/CC-David-CC/WebOS/blob/12f69a08059add02c2d55c896c86af15d8858b2f/docs/photocraft-account-mcp.md). The [WebOS wrapper](https://github.com/CC-David-CC/WebOS/blob/12f69a08059add02c2d55c896c86af15d8858b2f/assembly/viewer/photocraft-app.mjs) connects [the editor](../webos/chat-editor.mjs), Desktop and [Files](https://github.com/CC-David-CC/files/blob/949fccf1db467be8519aab0851c623207bee9e4d/src/photo-copy.mjs).

[Optimized Chromium checks](../webos/README.md#browser-graphics-checks-on-20-december-2026) exercised all 27 functions at 1320 px and 390 px touch emulation on Intel UHD 620, NVIDIA GTX 1060 and SwiftShader software rendering. Independent checks covered project contents, PNG pixels, exported layers and data sets. A manual stroke and an agent edit both survived a save and reopen. Replacing the target with identical bytes blocked a stale write and preserved the draft.

The wider 27-function checks used a scripted provider and simulated storage. The signed examples above cover a subset. Physical phones, optional CJK fonts and delivery of image results to the text-only R730 route were outside the signed tests.
