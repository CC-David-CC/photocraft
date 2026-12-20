#!/usr/bin/env python3
"""Build the account editor catalog from a real PhotoCraft stdio tools/list.

Run on the build host. No client, login, network access or open GUI is needed.
All file access requested of the CLI is confined to one disposable directory.
"""
from __future__ import annotations
import argparse
from copy import deepcopy
import json
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory


def inventory(cli, *, headless):
    with TemporaryDirectory(prefix="photo-mcp-") as tmp:
        call = [str(Path(cli).resolve(strict=True)), "mcp", *(["--headless"] if headless else []),
                "--automation-read-root", tmp, "--automation-write-root", tmp]
        request = [
            {"id": 1, "method": "initialize",
             "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                        "clientInfo": {"name": "photocraft-catalog", "version": "1"}}},
            {"method": "notifications/initialized"},
            {"id": 2, "method": "tools/list", "params": {}},
        ]
        # Keep stdin alive until tools/list completes. The native server may
        # cancel work outstanding at EOF.
        import selectors
        env = {"PATH": os.environ.get("PATH", ""), "HOME": tmp, "TMPDIR": tmp,
               "XDG_CONFIG_HOME": tmp, "XDG_DATA_HOME": tmp, "XDG_CACHE_HOME": tmp,
               "LANG": "C.UTF-8", "RAYON_NUM_THREADS": "2", "CRAFT_FLAGS": "AI-MCP",
               "CRAFT_MCP_DIR": tmp, "PHOTOCRAFT_CONFIG_DIR": tmp}
        with subprocess.Popen(call, cwd=tmp, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, bufsize=0) as server:
            try:
                with selectors.DefaultSelector() as wait:
                    wait.register(server.stdout, selectors.EVENT_READ)
                    for message in request:
                        server.stdin.write((json.dumps(dict(jsonrpc="2.0", **message)) + "\n").encode())
                        if "id" not in message:
                            continue
                        while True:
                            if not wait.select(40):
                                raise TimeoutError(message["method"])
                            reply = json.loads(server.stdout.readline(2**21))
                            if reply.get("id") == message["id"]:
                                break
                        if "result" not in reply:
                            raise ValueError(f"PhotoCraft refused {message['method']}")
                if reply["result"].get("nextCursor"):
                    raise ValueError("Incomplete PhotoCraft registry")
                return reply["result"]["tools"]
            finally:
                server.stdin.close()
                try:
                    server.wait(5)
                except subprocess.TimeoutExpired:
                    server.terminate()


def object_schema(properties, required=()):
    return dict(type="object", properties=properties, required=list(required), additionalProperties=False)


def narrow(tool, subset=None, description=None):
    item = deepcopy(tool)
    if description:
        item["description"] = description
    if subset is not None:
        schema = item["inputSchema"]
        old = schema.get("properties", {})
        if set(subset)-old.keys() or set(schema.get("required", []))-set(subset):
            raise ValueError(f"Changed native contract for {item['name']}")
        # Desktop property docs can promise ambient roots, unbounded
        # cancellation or wider limits. Reuse them only for unchanged fields.
        projected = deepcopy(subset)
        for key, bounds in projected.items():
            prop = old[key]
            if not isinstance(prop, dict):
                raise ValueError(f"Invalid field {item['name']}.{key}")
            original = prop.get("type")
            if original and bounds["type"] not in ([original] if isinstance(original,str) else original):
                raise ValueError(f"Changed type for {item['name']}.{key}")
            if (item["name"] == "command_list" or key in {"visible_only","stop_on_error","prefix","fit","center","delimiter"}) and prop.get("description"):
                bounds.setdefault("description", prop["description"])
        item["inputSchema"] = object_schema(projected, schema.get("required", []))
    return item


# Only the browser copy command adds an operation outside the CLI. It belongs
# to this registry so there is no parallel hand-maintained QCodex action list.
COPY = dict(name="flip_copy", description="Mirror one RGB or RGBA PNG horizontally as a new PNG in its folder. "
            "Use the original full /workspace/ path and a separate filename. No overwrite, automatic retry or existing link.",
            inputSchema=object_schema({"file": dict(type="string", minLength=1, maxLength=2059),
                                       "output": dict(type="string", minLength=5, maxLength=255)}, ["file", "output"]),
            annotations=dict(title="Flip copy", readOnlyHint=False, destructiveHint=False, idempotentHint=False, openWorldHint=False))

def project(native):
    if not isinstance(native, list) or not native:
        raise ValueError("Missing native PhotoCraft tools")
    tools = {}
    for item in native:
        key = item["name"]
        if key in tools or not re.fullmatch("[a-z][a-z0-9_]*", key) or item["inputSchema"].get("type") != "object":
            raise ValueError("Invalid or duplicate native tool")
        tools[key] = item
    linked = []
    def use(name, fields=None, description=None, required=None):
        item = narrow(tools.pop(name), fields, description)
        if required is not None:
            item["inputSchema"]["required"] = list(required)
        linked.append(item)
        return item

    text = dict(type="string", minLength=1, maxLength=256)
    path = dict(type="string", minLength=1, maxLength=2059, description="Full path in signed-in Files, starting with /workspace/.")
    dimension = dict(type="integer", minimum=1, maximum=4096, description="1 to 4096 pixels. The canvas can have up to 4194304 pixels.")
    side = dict(type="integer", minimum=1, maximum=1024, description="Longest side in pixels, from 1 to 1024. Defaults to 768.")
    index = dict(type="integer", minimum=0, maximum=0, description="The linked document has index 0.")
    boolean = dict(type="boolean")
    use("session_list", {}, "Inspect the one linked PhotoCraft canvas and its current revision.")
    use("agent_folders", {}, "Show the virtual workspace used by the linked PhotoCraft window.")
    use("doc_inspect", {"index": index}, "Read current layers, selection and history. Inspect again after the user edits the image.")
    use("ui_inspect", {}, "Inspect the active PhotoCraft tool, history state and linked document.")
    use("doc_open", {"path": path}, "Open an exact /workspace/ path to a saved .pcraft project. Inspect it before editing.")
    use("doc_new", {"width": dimension, "height": dimension, "name": text,
        "background": dict(type="string", enum=["white", "transparent", "black"])},
        "Create one RGB canvas. Defaults to 1920 by 1080. Maximum 4 megapixels. Do not replace an existing link.")
    use("doc_save", {"path": path}, "Save an editable .pcraft project. Supply a fresh /workspace/ path for Save As. "
        "Omit the path to save the linked project. A confirmed save ends the link.")
    use("doc_export", {"path": path}, "Export the current composite to a fresh /workspace/ PNG path without changing its project.", ["path"])
    png = dict(path=path, index=index)
    use("doc_place", {**png, "center": dict(type="array", minItems=2, maxItems=2,
        items=dict(type="number", minimum=-4096, maximum=4096)),
        "fit": boolean, "scale": dict(type="number", minimum=1, maximum=1600, description="Scale as a percentage. 100 means full size.")},
        "Embed an exact /workspace/ PNG as a smart object. RGB or RGBA, up to 16 MiB and 4194304 pixels. Use fit or scale, never both.")
    use("doc_replace_smart_object", {**png, "layer": dict(type="integer", minimum=1, maximum=9007199254740991,description="Numeric smart object layer id from doc_inspect.")},
        "Replace a smart object by numeric layer id from doc_inspect with an exact /workspace/ PNG. Same limits as doc_place.",
        ["path","layer"])
    use("doc_import_data_sets", {"path": path, "index": index, "delimiter": dict(type="string",enum=[",",";","\t"])},
        "Replace data sets from one /workspace/ UTF-8 CSV. Use a header with defined visibility or text variables, 1 to 16 rows and up to 256 KiB.")
    batch = {"dir": path, "index": index, "format": dict(type="string",enum=["png"])}
    bounds = " In one existing /workspace/ folder. Fresh PNGs only, up to 16 files, 16 megapixels total and 64 MiB. Check Files before any retry."
    use("doc_export_layers", {**batch, "visible_only": boolean, "prefix": text},
        "Export layers separately. Visible layers by default."+bounds)
    use("doc_export_data_sets", batch, "Render each data set as a separate file."+bounds)
    use("doc_select", {"index": index}, "Activate the only document in this linked editor, index 0. Cannot switch windows.")
    use("doc_close", {"index": index}, "Close only the linked clean, saved PhotoCraft project when asked. Never discards unsaved changes.")
    use("jobs_list", {}, "Check the last background placement started by this editor link.")
    use("jobs_cancel", {"job": dict(type="integer",minimum=1,maximum=9007199254740991,description="Required job id from this link only.")},
        "Cancel the background placement started by this link. Provide the job id from command_run. Never cancels other work.",["job"])
    use("ui_set", {"fields": object_schema({
        "tool": dict(type="string", enum=["brush", "pencil", "eraser", "move"]),
        "brushSize": dict(type="number", minimum=0.5, maximum=256),
        "zoom": dict(type="number", minimum=0.05, maximum=32),
        "fit": dict(type="boolean", enum=[True])})},
        "Choose a tool, set brush size in pixels or set the shared view. Set zoom (1 is 100 percent) or fit, never both.")
    event = object_schema({
        "kind": dict(type="string", enum=["down", "move", "up"]),
        "x": dict(type="number", minimum=0, maximum=4096), "y": dict(type="number", minimum=0, maximum=4096),
        "pressure": dict(type="number", minimum=0, maximum=1)}, ["kind","x","y"])
    use("ui_pointer", {"events": dict(type="array", minItems=2, maxItems=128, items=event, description="2 to 128 events in image coordinates."),
        "button": dict(type="string", enum=["left"])},
        "Draw one complete stroke with the current brush, pencil or eraser. Use down, optional moves and up in image coordinates.")
    control = use("control_call", {
        "method": dict(type="string", enum=["jobs.list", "ui.inspect", "engine.commands"]),
        "params": object_schema({})}, "Only read the current jobs, UI or available engine commands. No other control methods or arguments.")
    control["annotations"].update(readOnlyHint=True, destructiveHint=False, idempotentHint=True)
    use("ui_screenshot", {"max_side": side},
        "Capture this PhotoCraft editor window as PNG, including panels and tools. Never captures the surrounding desktop.")
    use("render_preview", {"index": index, "max_side": side},
        "Render the linked composite as a PNG. The original and its history are unchanged.")
    use("command_list", {"id": text, "compact": boolean, "filter": text, "enabled_only": boolean},
        "Discover commands enabled in this canvas. Request an exact id for parameters. Only accountParameters are accepted.")
    run = use("command_run", {"id": text, "params": dict(type="object", additionalProperties=True, description="Only accountParameters listed for this command."),
                   "wait": dict(type="boolean", description="Only file.placeEmbedded supports wait=false and returns a cancellable job id.")},
        "Run one command returned by command_list. Use only accountParameters. file.placeEmbedded takes doc_place parameters. "
        "Shared undo and redo require an explicit request.")
    step = deepcopy(run["inputSchema"])
    step["properties"]["wait"] = dict(type="boolean",enum=[True])
    use("command_batch", {"steps": dict(type="array", minItems=1, maxItems=16, items=step),
                        "stop_on_error": boolean},
        "Run 1 to 16 synchronous edits in order. No placement, files, undo or redo. Stops on the first error by default. Earlier edits remain in shared history.")
    use("ui_menu_invoke", {"id": text}, "Run an available menu item for canvas flips, right-angle rotation, selection or shared undo and redo.")
    unknown = tools.keys()
    if unknown:
        raise ValueError("Classify new native capabilities before release: "+", ".join(sorted(unknown)))
    return sorted([*linked, deepcopy(COPY)], key=lambda item: item["name"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("component", type=Path)
    parser.add_argument("--native", type=Path)
    args = parser.parse_args()
    # Headless omits UI methods, and the app bridge hides headless-only
    # imports. Ask the CLI for both views without opening a connection.
    raw = {key: inventory(args.cli, headless=(key == "headless")) for key in ("headless", "window")}
    if args.native:
        args.native.write_text(json.dumps(raw, sort_keys=True, indent=2)+"\n")
    union = {}
    for group in raw.values():
        for item in group:
            if union.setdefault(item["name"], item) != item:
                raise ValueError("Definition differs between native modes: " + item["name"])
    result = project(list(union.values()))
    args.component.mkdir(parents=True, exist_ok=True)
    (args.component / "mcp-tools.json").write_text(json.dumps(result, ensure_ascii=False, sort_keys=True, separators=(",", ":")), encoding="utf-8")


if __name__ == "__main__":
    main()
