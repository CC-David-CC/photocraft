//! The host resolves one versioned account read and verifies each create-only
//! write. No path in a tool request is passed to the engine as a local path.
use super::{Request, Step, valid_field};
use crate::PhotocraftApp;
use photocraft_doc::{DocId, Document, VarKind};
use photocraft_engine::jobs::Started;
use photocraft_engine::{EngineError, file_cmds, smart_cmds};
use serde_json::{Value, json};

const INVALID: &str = "Use a supported file, the linked document and an exact /workspace/ path.";
const LIMIT: &str = "Export up to 16 PNG files, 16 megapixels and 64 MiB in total.";
const MAX_IMAGE: usize = 16 * 1024 * 1024;
const MAX_FILES: usize = 16;

fn workspace(value: &Value) -> Result<&str, String> {
    let path = value.as_str().and_then(|s| s.strip_prefix("/workspace/")).ok_or(INVALID)?;
    if path.len() > 2048
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| p.is_empty() || p.starts_with('.') || p.trim() != p || p.len() > 255)
    {
        return Err(INVALID.into());
    }
    Ok(path)
}

// The account host checks the entire PNG chunk stream before sending it. Bound
// the dimensions independently here, before handing bytes to either decoder.
fn png_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() > MAX_IMAGE || bytes.len() < 45 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") || bytes[24] != 8 || !matches!(bytes[25], 2 | 6) {
        return Err(INVALID.into());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().map_err(|_| INVALID)?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().map_err(|_| INVALID)?);
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) || width * height > 4194304 {
        return Err(INVALID.into());
    }
    Ok((width, height))
}

fn safe_vars(doc: &Document) -> Result<(), String> {
    let defs = &doc.variables.defs;
    if defs.is_empty() || defs.len() > 32 || defs.iter().any(|def| matches!(def.kind, VarKind::PixelReplacement { .. })) {
        return Err("Define up to 32 text or visibility variables first. Replacement paths are unavailable.".into());
    }
    Ok(())
}

fn options(args: &Value, keys: &[&str]) -> bool {
    args.as_object().is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str()) || k == "index" && o[k] == 0))
}

#[derive(Default)]
struct Outputs {
    sizes: Vec<usize>,
    names: Vec<String>,
    bytes: Vec<u8>,
}
impl Outputs {
    fn push(&mut self, name: &str, data: &[u8], pixels: u64) -> Result<(), EngineError> {
        if self.sizes.len() >= MAX_FILES
            || pixels * (self.sizes.len() + 1) as u64 > 16 * 1024 * 1024
            || data.len() > 20 * 1024 * 1024
            || self.bytes.len() + data.len() > 64 * 1024 * 1024
        {
            return Err(EngineError::Other(LIMIT.into()));
        }
        if name.starts_with('.')
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
            || !name.ends_with(".png")
            || self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
            || !data.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            return Err(EngineError::Other("Check the PNG output names.".into()));
        }
        self.bytes.extend_from_slice(data);
        self.sizes.push(data.len());
        self.names.push(name.to_owned());
        Ok(())
    }
}

impl PhotocraftApp {
    /// Place or replace embedded PNG bytes, or parse an account CSV. These are
    /// the headless workspace command bodies, including their undo records.
    pub fn import_linked_file(&mut self, document: DocId, path: Option<&str>, packet: Value, bytes: Vec<u8>) -> Result<Value, String> {
        let Request { revision, name, arguments: args } = serde_json::from_value(packet).map_err(|_| INVALID)?;
        let (doc, _) = self.account_canvas(document, path, &json!({"revision":revision}))?;
        // command_run(wait=false) is the native non-blocking command form.
        // Limit this to the cooperative, byte-backed Place Embedded command.
        let (tool, args, background) = if name == "command_run" {
            let step: Step = serde_json::from_value(args).map_err(|_| INVALID)?;
            if step.id != "file.placeEmbedded" {
                return Err(INVALID.into());
            }
            ("doc_place", step.params.ok_or(INVALID)?, step.wait == Some(false))
        } else {
            (name.as_str(), args, false)
        };
        let leaf = workspace(&args["path"])?.rsplit('/').next().ok_or(INVALID)?;
        let ext = file_cmds::extension(leaf);
        let result = match tool {
            "doc_place" if ext.as_deref() == Some("png") && options(&args, &["path", "center", "fit", "scale"]) => {
                let (width, height) = png_size(&bytes)?;
                if args
                    .get("center")
                    .is_some_and(|v| !v.as_array().is_some_and(|p| p.len() == 2 && p.iter().all(|i| i.as_f64().is_some_and(|v| v.abs() <= 4096.0))))
                    || args.get("fit").is_some_and(|v| !v.is_boolean())
                    || (args.get("scale").is_some() && args.get("fit").is_some())
                {
                    return Err(INVALID.into());
                }
                if let Some(scale) = args.get("scale") {
                    let factor = scale.as_f64().ok_or(INVALID)? / 100.0;
                    let w = (f64::from(width) * factor).ceil();
                    let h = (f64::from(height) * factor).ceil();
                    if !(0.01..=16.0).contains(&factor) || w > 4096.0 || h > 4096.0 || w * h > 4194304.0 {
                        return Err(INVALID.into());
                    }
                }
                let mut params = args.clone();
                if let Some(map) = params.as_object_mut() {
                    map.remove("path");
                    map.remove("index");
                }
                if background {
                    self.session.start_place_bytes(leaf, bytes, None, params).map(|started| match started {
                        Started::Done(value) => value,
                        Started::Job(job) => {
                            self.account_save.linked_job = Some((document, job));
                            json!({"job":job.0})
                        }
                    })
                } else {
                    file_cmds::place_bytes(&mut self.session, leaf, bytes, None, &params)
                }
            }
            "doc_replace_smart_object" if ext.as_deref() == Some("png") && options(&args, &["path", "layer"]) && valid_field("layer", &args["layer"]) => {
                png_size(&bytes)?;
                smart_cmds::replace_contents_from_bytes(&mut self.session, &json!({"layer":args["layer"]}), leaf, bytes)
            }
            "doc_import_data_sets" if ext.as_deref() == Some("csv") && options(&args, &["path", "delimiter"]) => {
                safe_vars(doc)?;
                if bytes.is_empty() || bytes.len() > 256 * 1024 {
                    return Err(INVALID.into());
                }
                let text = std::str::from_utf8(&bytes).map_err(|_| INVALID)?;
                let delimiter = args.get("delimiter").map_or(Some(","), Value::as_str);
                if !matches!(delimiter, Some("," | ";" | "\t"))
                    || text.contains('\0')
                    || !(2..=17).contains(&text.lines().filter(|row| !row.trim().is_empty()).count())
                {
                    return Err("Use a UTF-8 CSV with a header and 1 to 16 single-line rows.".into());
                }
                photocraft_engine::import_data_sets_text(&mut self.session, text, &json!({"delimiter":delimiter}))
            }
            _ => return Err(INVALID.into()),
        }
        .map_err(|e| e.to_string())?;
        let state = self.account_project_state().filter(|s| s.document == document).ok_or("The canvas changed during the import.")?;
        self.ctx().request_repaint();
        Ok(json!({"revision":state.revision.to_string(),"result":result}))
    }

    /// Finish the whole native export before the host tries any writes. The
    /// split points and unique leaf names are checked again by the recipient.
    pub fn export_linked_files(&self, document: DocId, path: Option<&str>, packet: Value) -> Result<(Value, Vec<u8>), String> {
        let Request { revision, name, arguments: args } = serde_json::from_value(packet).map_err(|_| INVALID)?;
        let (doc, _) = self.account_canvas(document, path, &json!({"revision":revision}))?;
        workspace(&args["dir"])?;
        if args.get("format").is_some_and(|v| v != "png") {
            return Err(INVALID.into());
        }
        let pixels = doc.size.area();
        let mut out = Outputs::default();
        let write = |name: &str, bytes: &[u8]| out.push(name, bytes, pixels);
        let report = match name.as_str() {
            "doc_export_layers" if options(&args, &["dir", "format", "prefix", "visible_only"]) => {
                let mut params = json!({"format":"png"});
                if let Some(v) = args.get("prefix") {
                    if !valid_field("name", v) || v.as_str().is_some_and(|s| s.contains(['/', '\\', ':']) || s.starts_with('.')) {
                        return Err(INVALID.into());
                    }
                    params["prefix"] = v.clone();
                }
                if let Some(v) = args.get("visible_only") {
                    if !v.is_boolean() {
                        return Err(INVALID.into());
                    }
                    params["visibleOnly"] = v.clone();
                }
                let report = file_cmds::export_layers_report_with(&self.session, &params, write).map_err(|e| e.to_string())?;
                json!({"count":report.files.len(),"files":report.files,"skipped":report.skipped})
            }
            "doc_export_data_sets" if options(&args, &["dir", "format"]) => {
                safe_vars(doc)?;
                let count = doc.variables.data_sets.len();
                if !(1..=MAX_FILES).contains(&count) || pixels * count as u64 > 16 * 1024 * 1024 {
                    return Err(LIMIT.into());
                }
                let report = photocraft_engine::export_data_sets_report_with(&self.session, &json!({"format":"png"}), write).map_err(|e| e.to_string())?;
                if report.files.len() != count || report.stopped.is_some() || !report.skipped.is_empty() {
                    return Err("Check the data sets before exporting.".into());
                }
                report.json(report.files.clone())
            }
            _ => return Err(INVALID.into()),
        };
        if out.names.is_empty() || report["files"] != json!(out.names) || report.to_string().len() > 16384 {
            return Err("Check the export file list.".into());
        }
        Ok((json!({"revision":revision,"result":report,"lengths":out.sizes}), out.bytes))
    }
}
