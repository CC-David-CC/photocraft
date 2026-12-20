//! Synchronous MCP calls on the one PhotoCraft canvas lent by the account window.
//! Files and window lifetime are owned by the host. Never dispatch arbitrary UI
//! or automation methods, load an asset by path, or complete a person's gesture.
mod files;

use photocraft_doc::DocId;
use photocraft_engine::{commands, inspect};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::PhotocraftApp;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    revision: String,
    name: String,
    arguments: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    id: String,
    params: Option<Value>,
    wait: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    steps: Vec<Step>,
    stop_on_error: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    id: Option<String>,
    filter: Option<String>,
    compact: Option<bool>,
    enabled_only: Option<bool>,
}

// Each shape describes just the in-memory, synchronous part of a command.
// Unknown commands, file operations, scripts, delayed jobs and modal continuations
// cannot enter account automation through a nested batch either.
fn fields(id: &str) -> Option<&'static [&'static str]> {
    Some(match id {
        "edit.undo"
        | "edit.redo"
        | "image.imageRotation.90cw"
        | "image.imageRotation.90ccw"
        | "image.imageRotation.180"
        | "image.imageRotation.flipCanvasHorizontal"
        | "image.imageRotation.flipCanvasVertical"
        | "image.adjustments.invert"
        | "image.adjustments.desaturate"
        | "image.adjustments.equalize"
        | "image.autoTone"
        | "image.autoContrast"
        | "image.autoColor"
        | "layer.new.layerFromBackground"
        | "layer.new.backgroundFromLayer"
        | "layer.new.layerViaCopy"
        | "layer.new.layerViaCut"
        | "layer.mergeDown"
        | "layer.mergeVisible"
        | "layer.flattenImage"
        | "layer.arrange.bringToFront"
        | "layer.arrange.bringForward"
        | "layer.arrange.sendBackward"
        | "layer.arrange.sendToBack"
        | "layer.groupLayers"
        | "layer.ungroupLayers"
        | "layer.createClippingMask"
        | "layer.releaseClippingMask"
        | "select.all"
        | "select.deselect"
        | "select.reselect"
        | "select.inverse"
        | "edit.transform.flipHorizontal"
        | "edit.transform.flipVertical"
        | "filter.blur.blur"
        | "filter.blur.blurMore"
        | "filter.sharpen.sharpen"
        | "filter.sharpen.sharpenMore"
        | "filter.sharpen.sharpenEdges" => &[],
        "image.variables.define" => &["defs"],
        "edit.fill" => &["contents", "color"],
        "edit.fillBackground" | "edit.fillForeground" => &[],
        "paint.stroke" => &["points", "color", "size", "hardness", "opacity", "flow", "erase", "seed"],
        "layer.new.layer" => &["name", "opacity", "mode", "position"],
        "layer.new.group" => &["name"],
        "layer.setProps" => &["layer", "name", "opacity", "visible", "blend"],
        "layer.select" | "layer.delete" => &["layer"],
        "layer.duplicate" => &["layer", "name"],
        "select.rect" => &["x", "y", "width", "height", "ellipse"],
        "image.adjustments.brightnessContrast" => &["brightness", "contrast"],
        "image.adjustments.threshold" => &["level"],
        "image.adjustments.posterize" => &["levels"],
        "image.adjustments.hueSaturation" => &["hue", "saturation", "lightness"],
        _ => return None,
    })
}

fn points_ok(points: &[Value]) -> bool {
    if !(1..=128).contains(&points.len()) {
        return false;
    }
    let mut last: Option<(f64, f64)> = None;
    let mut length = 0.;
    for point in points {
        let Some(row) = point.as_array().filter(|row| (2..=3).contains(&row.len())) else { return false };
        let (Some(x), Some(y)) = (row[0].as_f64(), row[1].as_f64()) else { return false };
        if !(0.0..=4096.0).contains(&x) || !(0.0..=4096.0).contains(&y) || row.get(2).is_some_and(|v| !valid_field("opacity", v)) {
            return false;
        }
        if let Some((a, b)) = last {
            length += (a - x).hypot(b - y);
        }
        last = Some((x, y));
    }
    length <= 8192.0
}

fn valid_field(key: &str, value: &Value) -> bool {
    match key {
        "color" => value.as_str().and_then(|s| s.strip_prefix('#')).is_some_and(|rgb| rgb.len() == 6 && rgb.bytes().all(|b| b.is_ascii_hexdigit())),
        "contents" => matches!(value.as_str(), Some("white" | "black" | "gray" | "foreground" | "background" | "color")),
        "defs" => value.as_array().is_some_and(|defs| {
            (1..=32).contains(&defs.len())
                && defs.iter().all(|d| {
                    d.as_object().is_some_and(|o| o.len() == 3)
                        && d["type"] == "visibility"
                        && valid_field("layer", &d["layer"])
                        && valid_field("name", &d["name"])
                })
        }),
        "points" => value.as_array().is_some_and(|rows| points_ok(rows)),
        "seed" => value.as_u64().is_some_and(|v| v <= 9_007_199_254_740_991),
        "size" => value.as_f64().is_some_and(|v| (0.5..=256.0).contains(&v)),
        "position" => matches!(value.as_str(), Some("above" | "below")),
        "name" | "blend" | "mode" => value.as_str().is_some_and(|s| !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)),
        "visible" | "ellipse" | "erase" => value.is_boolean(),
        "layer" => value.as_u64().is_some_and(|v| v > 0 && v <= 9_007_199_254_740_991),
        "x" | "y" => value.as_i64().is_some_and(|n| (-4096..=4096).contains(&n)),
        "width" | "height" => value.as_u64().is_some_and(|n| (1..=4096).contains(&n)),
        "opacity" | "hardness" | "flow" => value.as_f64().is_some_and(|v| (0.0..=1.0).contains(&v)),
        "level" => value.as_u64().is_some_and(|n| (1..=255).contains(&n)),
        "levels" => value.as_u64().is_some_and(|n| (2..=255).contains(&n)),
        "hue" => value.as_f64().is_some_and(|v| v.abs() <= 180.0),
        "saturation" | "lightness" => value.as_f64().is_some_and(|v| v.abs() <= 100.0),
        "brightness" => value.as_f64().is_some_and(|v| v.abs() <= 150.0),
        "contrast" => value.as_f64().is_some_and(|v| (-50.0..=100.0).contains(&v)),
        _ => false,
    }
}

impl Step {
    fn checked(self) -> Result<(String, Value), String> {
        let keys = fields(&self.id).ok_or("Use a command returned by command_list for this canvas.")?;
        let params = self.params.unwrap_or_else(|| json!({}));
        let args = params.as_object().ok_or("Expected a command parameter object.")?;
        if self.wait == Some(false)
            || commands::find(&self.id).is_none()
            || !args.iter().all(|(k, v)| keys.contains(&k.as_str()) && valid_field(k, v))
            || self.id == "image.variables.define" && !args.contains_key("defs")
            || self.id == "paint.stroke" && !args.contains_key("points")
            || self.id == "edit.fill" && args.get("contents").is_some_and(|v| v != "color") && args.contains_key("color")
            || self.id == "layer.select" && !args.contains_key("layer")
            || self.id == "layer.setProps" && !args.keys().any(|k| k != "layer")
            || self.id == "select.rect" && !["x", "y", "width", "height"].iter().all(|key| args.contains_key(*key))
        {
            return Err("Unsupported PhotoCraft command arguments. Inspect command_list first.".into());
        }
        Ok((self.id, params))
    }
}

// Do not change the current tool until every field is validated. This is a
// small projection of the desktop controls bound to the account canvas.
fn linked_ui_set(app: &mut PhotocraftApp, args: &Value) -> Result<Value, String> {
    use crate::Tool;
    let fields = args["fields"].as_object().filter(|o| !o.is_empty()).ok_or("Expected fields.")?;
    let tool = match fields.get("tool") {
        Some(v) => match v.as_str() {
            Some("brush") => Some(Tool::Brush),
            Some("pencil") => Some(Tool::Pencil),
            Some("eraser") => Some(Tool::Eraser),
            Some("move") => Some(Tool::Move),
            _ => return Err("Choose brush, pencil, eraser or move.".into()),
        },
        None => None,
    };
    if !fields.iter().all(|(k, v)| match k.as_str() {
        "tool" => true,
        "brushSize" => valid_field("size", v),
        "zoom" => v.as_f64().is_some_and(|n| (0.05..=32.0).contains(&n)),
        "fit" => v == true,
        _ => false,
    }) || fields.contains_key("zoom") && fields.contains_key("fit")
    {
        return Err("Use tool, brushSize, zoom or fit.".into());
    }
    let index = app.session.active_index().ok_or("No active document.")?;
    let doc = &app.session.documents()[index].doc;
    let size = craft::behavior::kurbo::Size::new(f64::from(doc.size.width), f64::from(doc.size.height));
    if app.ui.views.get(index).is_none() {
        return Err("Wait for the canvas to be visible.".into());
    }
    if let Some(tool) = tool {
        crate::tool_memory::select(app, tool);
        crate::paint_mouse::sync_tool_brush(app);
    }
    if let Some(v) = fields.get("brushSize") {
        app.run("tools.setBrush", json!({"brush":{"size":v}}))?;
    }
    let view = &mut app.ui.views[index];
    if let Some(z) = fields.get("zoom").and_then(Value::as_f64) {
        view.zoom_animating = false;
        view.zoom_anchor = None;
        view.zoom = craft::behavior::canvas::ZoomScheme::PHOTOSHOP.clamp(z, size) as f32;
        view.clear_pending();
    } else if fields.contains_key("fit") {
        view.zoom_animating = false;
        view.zoom_anchor = None;
        view.clear_pending();
        view.place(craft::ui::canvas::ViewCommands::FitOnScreen);
    }
    Ok(json!({"tool":format!("{:?}",app.ui.tool),"zoom":app.current_zoom()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointerEvent {
    kind: String,
    x: f64,
    y: f64,
    pressure: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gesture {
    events: Vec<PointerEvent>,
    button: Option<String>,
}

// Use the same tool host, pen samples and per-document coordinates as native
// ui.pointer. Only one bounded press, motion and release may be queued, so a
// cancelled request never leaves the human holding a synthetic mouse button.
fn linked_pointer(app: &PhotocraftApp, args: Value) -> Result<Value, String> {
    use crate::Tool;
    use craft::behavior::{PointerButton, PointerSample, kurbo::Point};
    use craft::ui::canvas::{ToolHost, ToolInput};
    let invalid = "Send a complete left-button brush gesture in document coordinates.";
    let Gesture { events, button } = serde_json::from_value(args).map_err(|_| invalid)?;
    if !(2..=128).contains(&events.len())
        || button.as_deref().is_some_and(|b| b != "left")
        || !matches!(app.ui.tool, Tool::Brush | Tool::Pencil | Tool::Eraser)
        || !app.linked_pointer_idle()
    {
        return Err(invalid.into());
    }
    let ctx = app.ctx();
    let index = app.session.active_index().ok_or(invalid)?;
    let canvas = crate::canvas::document_display::CanvasHost::primary(app, index).canvas_id();
    let view = ToolHost::shown_space(ctx, canvas).ok_or("Show the canvas before using the pointer.")?.view;
    let size = app.session.documents()[index].doc.size;
    let mut inputs = Vec::with_capacity(events.len());
    let mut length = 0.0;
    for (i, step) in events.iter().enumerate() {
        let pressure = step.pressure.unwrap_or(1.);
        let xy = Point::new(step.x, step.y);
        let at = view.to_screen(xy);
        if !(0.0..f64::from(size.width)).contains(&step.x)
            || !(0.0..f64::from(size.height)).contains(&step.y)
            || !at.x.is_finite()
            || !at.y.is_finite()
            || !(0.0..=1.0).contains(&pressure)
        {
            return Err(invalid.into());
        }
        if i > 0 {
            length += (step.x - events[i - 1].x).hypot(step.y - events[i - 1].y);
            if length > 8192. {
                return Err(invalid.into());
            }
        }
        let sample = PointerSample::new(pressure);
        let input = match step.kind.as_str() {
            "down" if i == 0 => ToolInput::down(PointerButton::Primary, at).sample(sample),
            "move" if i > 0 && i + 1 < events.len() => ToolInput::moved(at).sample(sample),
            "up" if i + 1 == events.len() => ToolInput::up(at),
            _ => return Err(invalid.into()),
        };
        inputs.push(input);
    }
    for input in inputs {
        ToolHost::inject(ctx, canvas, input);
    }
    ctx.request_repaint();
    Ok(json!({"events":events.len()}))
}

impl PhotocraftApp {
    pub fn linked_pointer_idle(&self) -> bool {
        craft::ui::runtime::windows::WindowHost::of(self.ctx()).injected_idle()
    }

    pub fn finish_linked_pointer(&self, document: DocId, path: Option<&str>, before: &Value) -> Result<Value, String> {
        let state = self.account_project_state().filter(|s| s.document == document).ok_or("The canvas closed.")?;
        let next = state.revision.to_string();
        self.account_canvas(document, path, &json!({"revision":next}))?;
        if before["revision"] == next {
            return Err("This stroke made no document change. Inspect the active tool and layer.".into());
        }
        Ok(json!({"revision":next,"result":before["result"]}))
    }

    fn linked_ui(&self) -> Result<Value, String> {
        let live = self.session.active().ok_or("No open canvas.")?;
        Ok(json!({"tool":format!("{:?}",self.ui.tool),"session":inspect::session(&self.session),"zoom":self.current_zoom(),
            "canUndo":live.history.can_undo(),"canRedo":live.history.can_redo(),"activeLayer":live.active_layer.map(|layer|layer.0)}))
    }

    /// Check both ends of a frame capture. A revision change invalidates the
    /// capture even if the next frame still shows the same document.
    pub fn verify_linked_canvas(&self, document: DocId, path: Option<&str>, args: &Value) -> Result<(), String> {
        self.account_canvas(document, path, args).map(|_| ())
    }

    /// Capture the exact reviewed canvas for a conditional account save. Unlike
    /// the end-session command, this must never commit an unfinished human edit.
    pub fn begin_linked_save(&mut self, document: DocId, path: Option<&str>, revision: u64, destination: &str) -> Result<(), String> {
        super::validate_path(destination)?;
        self.account_canvas(document, path, &json!({"revision":revision.to_string()}))?;
        let settings = self.save_settings();
        self.write_document(destination.to_owned(), &settings, false).map(|_| ())
    }

    fn linked_command_list(&self, query: Query) -> Value {
        let mut rows = Vec::new();
        for command in commands::command_specs() {
            let keys = if command.id == "file.placeEmbedded" {
                &["path", "center", "fit", "scale"][..]
            } else if let Some(keys) = fields(command.id) {
                keys
            } else {
                continue;
            };
            if query.id.as_ref().is_some_and(|id| id != command.id) {
                continue;
            }
            let reason = (command.enabled)(&self.session).err();
            if reason.is_some() && query.enabled_only == Some(true) {
                continue;
            }
            let mut row = commands::list_entry(&self.session, command, reason);
            if query.filter.as_ref().is_some_and(|q| !commands::list_entry_matches(&row, q)) {
                continue;
            }
            if query.compact == Some(true) {
                row = json!({"id":command.id,"label":row["label"],"enabled":row["enabled"]});
            } else {
                row["accountParameters"] = json!(keys);
                if command.id == "file.placeEmbedded" {
                    row["accountUsage"] = json!("Single command_run only. Use a /workspace/ PNG and scale in percent. wait=false starts a cancellable job.");
                }
            }
            rows.push(row);
        }
        Value::Array(rows)
    }

    fn linked_step(&mut self, id: &str, params: Value) -> Result<Value, String> {
        let command = commands::find(id).ok_or("No such PhotoCraft command.")?;
        (command.enabled)(&self.session)?;
        let prior = std::mem::replace(&mut self.programmatic_playback, true);
        let result = self.run(id, params);
        self.programmatic_playback = prior;
        result
    }

    // A running job makes account_canvas correctly refuse edits. Status
    // and cancellation are the only operations allowed through that barrier.
    // The writer also records the id it received, so another link cannot
    // adopt jobs from the same window, even on the very same revision.
    fn linked_job_request(&mut self, document: DocId, path: Option<&str>, revision: &str, cancel: Option<u64>) -> Result<Value, String> {
        let invalid = "Inspect the current canvas and the job started by this link.";
        let state = self.account_project_state().ok_or(invalid)?;
        let live = self.session.active().ok_or(invalid)?;
        if state.document != document
            || live.doc.id != document
            || live.path.as_deref() != path
            || state.revision.to_string() != revision
            || !state.capturable
            || state.unfinished_edit
            || self.session.documents().len() != 1
            || self.saving()
            || self.file_dialog_open()
            || self.discard.is_some()
        {
            return Err(invalid.into());
        }
        let own = self.account_save.linked_job.filter(|(doc, _)| *doc == document).map(|(_, id)| id);
        let result = if let Some(id) = cancel {
            let job = own.filter(|key| key.0 == id).ok_or(invalid)?;
            let record = self
                .session
                .jobs_with_recent()
                .into_iter()
                .find(|r| r.id == job && r.document == Some(document) && r.command == "file.placeEmbedded")
                .ok_or(invalid)?;
            if record.state == "running" {
                self.session.execute("jobs.cancel", json!({"job":id})).map_err(|e| e.to_string())?
            } else {
                json!({"cancelled":0,"state":record.state})
            }
        } else {
            let jobs: Vec<_> = self
                .session
                .jobs_with_recent()
                .into_iter()
                .filter(|r| Some(r.id) == own && r.document == Some(document) && r.command == "file.placeEmbedded")
                .collect();
            json!({"jobs":jobs})
        };
        self.ctx().request_repaint();
        Ok(json!({"revision":revision,"result":result}))
    }

    /// The host checks the owner, focus, command, arguments and lifetime at
    /// admission. Check document and revision again at the actual point of use.
    pub fn execute_linked_tool(&mut self, document: DocId, path: Option<&str>, packet: Value) -> Result<Value, String> {
        let invalid = "The PhotoCraft tool arguments are invalid.";
        let Request { revision, name, arguments: args } = serde_json::from_value(packet).map_err(|_| invalid)?;
        let obj = args.as_object().ok_or(invalid)?;
        if name == "jobs_list" && obj.is_empty()
            || name == "control_call" && (args == json!({"method":"jobs.list"}) || args == json!({"method":"jobs.list","params":{}}))
        {
            return self.linked_job_request(document, path, &revision, None);
        }
        if name == "jobs_cancel" && obj.len() == 1 {
            return self.linked_job_request(document, path, &revision, Some(args["job"].as_u64().ok_or(invalid)?));
        }
        self.account_canvas(document, path, &json!({"revision":revision}))?;
        let result = match name.as_str() {
            "session_list" if obj.is_empty() => inspect::session(&self.session),
            "doc_inspect" if obj.is_empty() || args == json!({"index":0}) => inspect::document(self.session.active().ok_or("No open canvas.")?),
            "doc_select" if args == json!({"index":0}) && self.session.active_index() == Some(0) => {
                self.run("document.activate", json!({"document":0}))?;
                inspect::session(&self.session)
            }
            "ui_inspect" if obj.is_empty() => self.linked_ui()?,
            "doc_close" if (obj.is_empty() || args == json!({"index":0})) && path.is_some() => {
                let state = self.account_project_state().ok_or(invalid)?;
                if state.dirty {
                    return Err("Save changes before closing the linked project.".into());
                }
                json!({"readyToClose":true})
            }
            "ui_set" if obj.len() == 1 => linked_ui_set(self, &args)?,
            "ui_pointer" => linked_pointer(self, args)?,
            "control_call" if obj.keys().all(|k| k == "method" || k == "params") && obj.get("params").is_none_or(|p| p == &json!({})) => {
                match args["method"].as_str() {
                    Some("ui.inspect") => self.linked_ui()?,
                    Some("engine.commands") => self.linked_command_list(serde_json::from_value(json!({})).map_err(|_| invalid)?),
                    _ => return Err(invalid.into()),
                }
            }
            "command_list" => self.linked_command_list(serde_json::from_value(args).map_err(|_| invalid)?),
            "command_run" => {
                let step: Step = serde_json::from_value(args).map_err(|_| invalid)?;
                let (id, params) = step.checked()?;
                self.linked_step(&id, params)?
            }
            "command_batch" => {
                let batch: Batch = serde_json::from_value(args).map_err(|_| invalid)?;
                if !(1..=16).contains(&batch.steps.len()) {
                    return Err("Use one to sixteen commands per batch.".into());
                }
                // Validate the scope of *all* steps before the first edit. Engine
                // preconditions can change after each step, just as on desktop.
                let steps = batch.steps.into_iter().map(Step::checked).collect::<Result<Vec<_>, _>>()?;
                let mut results = Vec::new();
                let mut failed = 0usize;
                for (id, params) in steps {
                    match self.linked_step(&id, params) {
                        Ok(value) => results.push(json!({"ok":true,"result":value})),
                        Err(error) => {
                            failed += 1;
                            results.push(json!({"ok":false,"error":error}));
                            if batch.stop_on_error.unwrap_or(true) {
                                break;
                            }
                        }
                    }
                }
                json!({"completed":results.len()-failed,"failed":failed,"results":results})
            }
            "ui_menu_invoke" if obj.len() == 1 => {
                let id = args["id"].as_str().ok_or(invalid)?;
                if !matches!(
                    id,
                    "edit.undo"
                        | "edit.redo"
                        | "image.imageRotation.90cw"
                        | "image.imageRotation.90ccw"
                        | "image.imageRotation.180"
                        | "image.imageRotation.flipCanvasHorizontal"
                        | "image.imageRotation.flipCanvasVertical"
                        | "select.all"
                        | "select.deselect"
                        | "select.inverse"
                ) || !crate::menus::is_enabled(self, id)
                {
                    return Err("That menu action is unavailable in this canvas.".into());
                }
                let ctx = self.ctx().clone();
                crate::menus::invoke(self, &ctx, id, json!({}))?
            }
            _ => return Err(invalid.into()),
        };
        let state = self.account_project_state().filter(|s| s.document == document).ok_or("The canvas changed during the call.")?;
        self.ctx().request_repaint();
        Ok(json!({"revision":state.revision.to_string(),"result":result}))
    }
}
