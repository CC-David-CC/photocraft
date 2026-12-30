//! Save identity belongs to the editable document, after a successful write only.

use crate::{ExportSettings, PhotocraftApp, Services, menus};
use photocraft_engine::Session;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

fn app() -> Box<PhotocraftApp> {
    app_over(None)
}

/// The app over the file service `files` (the framework takes it when the app is built).
fn app_over(files: Option<std::sync::Arc<dyn craft::host::Files>>) -> Box<PhotocraftApp> {
    let mut app = PhotocraftApp::new(
        Session::new(),
        Services {
            files,
            import: Some(Box::new(|name, bytes, opts| {
                photocraft_io::import_with_options(name, bytes, opts).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string())
            })),
            export: Some(Box::new(|doc, path, _| {
                photocraft_io::export(doc, path, &Default::default()).map(|r| (r.bytes, r.warnings)).map_err(|e| e.to_string())
            })),
            write: Some(Box::new(|_, _| Ok(()))),
            automation_write: Some(Box::new(|_, _| Ok(()))),
            ..Default::default()
        },
    );
    app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-1"})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    app
}

fn identity(app: &PhotocraftApp) -> (String, Option<String>, u64, u64) {
    let st = app.session.active().unwrap();
    (st.doc.name.clone(), st.path.clone(), st.revision, st.saved_revision)
}

#[test]
fn account_open_adopts_the_decoded_project_once_and_never_opens_invalid_bytes() {
    let source = app();
    let original = &source.session.active().unwrap().doc;
    let bytes = photocraft_format::save_to_bytes(original, &Default::default()).unwrap();
    let mut editor = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    assert!(editor.start_account_document(Some(("Pictures/Broken.pcraft", b"broken")), None).is_err());
    assert!(editor.start_account_document(Some(("../Outside.pcraft", &bytes)), None).is_err());
    assert!(editor.session.documents().is_empty());

    let path = "Pictures/Copy.pcraft";
    let (id, revision) = editor.start_account_document(Some((path, &bytes)), None).unwrap();
    let live = editor.session.active().unwrap();
    assert_eq!(live.path.as_deref(), Some(path));
    assert_eq!(live.doc.id, id);
    assert_eq!(live.saved_revision, revision);
    assert_eq!(live.doc.name, "Copy.pcraft");
    assert_eq!(live.doc.layers.len(), original.layers.len());
    assert_eq!(live.doc.size, original.size);
    assert!(!live.is_dirty());
    assert!(editor.start_account_document(None, None).is_err());
    assert_eq!(editor.session.documents().len(), 1);
}

#[test]
fn account_import_uses_the_native_decoder_without_a_saved_binding() {
    let mut source = app();
    let original = &source.session.active().unwrap().doc;
    let bytes = photocraft_format::save_to_bytes(original, &Default::default()).unwrap();
    let mut editor = PhotocraftApp::new(
        Session::new(),
        Services { import: source.services.import.take(), account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() },
    );
    assert!(editor.start_account_import("Broken.png", b"broken").is_err());
    assert!(editor.session.documents().is_empty());
    editor.start_account_import("Local.pcraft", &bytes).unwrap();
    let (id, _) = editor.finish_account_import().unwrap().unwrap();
    let live = editor.session.active().unwrap();
    assert_eq!(live.path, None);
    assert_eq!(live.doc.size, original.size);
    assert_eq!(live.doc.layers.len(), original.layers.len());
    assert!(live.is_dirty());
    assert!(editor.capture_account_recovery(id, editor.account_project_state().unwrap().recovery_revision).is_ok());
    assert!(editor.open_bytes("Second.pcraft", &bytes).is_err());
    assert_eq!(editor.session.documents().len(), 1);
    assert_eq!(editor.session.active().unwrap().doc.id, id);
}

#[test]
fn account_linked_asset_can_be_replaced_with_embedded_contents() {
    use photocraft_doc::{LayerContent, SmartSource};
    use std::sync::Arc;

    let mut source = app();
    let png = photocraft_io::export(&source.session.active().unwrap().doc, "art.png", &Default::default()).unwrap().bytes;
    source.place_bytes("art.png", png.clone(), Some("/legacy/graphics/art.png".into())).unwrap();
    let original = source.session.active().unwrap();
    let layer_id = original.active_layer.unwrap();
    let LayerContent::Smart(smart) = &original.doc.layer(layer_id).unwrap().content else { panic!("expected a linked smart object") };
    let placement = smart.placement_json();
    assert!(smart.cache.is_some());
    let project = photocraft_format::save_to_bytes(&original.doc, &Default::default()).unwrap();

    let mut editor = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    editor.start_account_document(Some(("Pictures/Legacy.pcraft", &project)), None).unwrap();
    assert!(editor.ui.status.contains("Replace Contents"));
    assert!(!editor.ui.status.contains("/legacy/graphics"));
    let open = editor.session.active().unwrap();
    assert!(!open.is_dirty());
    let LayerContent::Smart(linked) = &open.doc.layer(layer_id).unwrap().content else { panic!("expected preserved linked layer") };
    assert!(linked.cache.is_some());
    assert_eq!(linked.placement_json(), placement);

    photocraft_engine::smart_cmds::replace_contents_bytes(&mut editor.session, layer_id, "art.png", png.clone()).unwrap();
    let edited = editor.session.active().unwrap();
    assert!(edited.is_dirty());
    let saved = photocraft_format::save_to_bytes(&edited.doc, &Default::default()).unwrap();
    let recovered = photocraft_format::load_from_bytes(&saved).unwrap();
    let LayerContent::Smart(portable) = &recovered.layer(layer_id).unwrap().content else { panic!("expected embedded coverage") };
    assert_eq!(portable.source, SmartSource::Embedded { file_name: "art.png".into(), bytes: Arc::new(png) });
    assert_eq!(portable.placement_json(), placement);
}

fn answer_unsaved(app: &mut PhotocraftApp, ctx: &egui::Context, choice: &str) {
    crate::discard_ui::take(app, ctx);
    let dialog = crate::discard_ui::host_id(app).expect("unsaved-changes question");
    app.framework.dialogs.set_json_field(ctx, dialog, "choice", json!(choice)).unwrap();
    crate::dialogs::confirm(app, ctx, dialog).unwrap();
}

#[test]
fn account_state_keeps_dirty_smart_object_work_bound_to_the_project() {
    let mut fixture = app();
    fixture.run("layer.newFillLayer.pattern", json!({"pattern":"Bricks"})).unwrap();
    fixture.run("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
    let document = &fixture.session.active().unwrap().doc;
    let smart_layer = fixture.session.active().unwrap().active_layer.unwrap();
    let bytes = photocraft_format::save_to_bytes(document, &Default::default()).unwrap();
    let mut editor = PhotocraftApp::new(
        Session::new(),
        Services {
            account_save: Some(Box::new(|_, _| panic!("smart object Save must update its parent in memory"))),
            account_window_close: Some(Box::new(|| panic!("closing the smart tab must keep the account window"))),
            ..Default::default()
        },
    );
    let project = "Pictures/Project.pcraft";
    let context = editor.ctx().clone();
    let (root, revision) = editor.start_account_document(Some((project, &bytes)), None).unwrap();
    editor.run("layer.smartObjects.editContents", json!({"layer":smart_layer.0})).unwrap();
    // The first Edit Contents now explains that saving updates the parent. Don't
    // take a recovery snapshot until the user has answered that prompt.
    let hint = crate::dialogs::alerts::prompt_tagged::<crate::dialogs::alerts::AlertOnce>(&editor).expect("first edit hint");
    assert!(!editor.account_project_state().unwrap().capturable);
    crate::dialogs::alerts::feed_restored_warning(&mut editor, &context);
    crate::dialogs::confirm(&mut editor, &context, hint).unwrap();
    editor.run("layer.new.layer", json!({"name":"Nested edit"})).unwrap();
    let state = editor.account_project_state().unwrap();
    assert_eq!((state.document, state.revision), (root, revision));
    assert!(state.dirty && state.operation_pending);
    assert!(state.capturable && !state.autosave_eligible);
    assert!(editor.check_account_pause(root, revision, true, false).is_err());
    assert!(editor.execute_account_operation(root, Some(project), "document.inspect", json!({})).is_err());
    assert!(editor.save_as(Some("Pictures/Other.pcraft".into())).unwrap_err().contains("smart object"));

    editor.run("layer.new.layer", json!({"name":"Second nested edit"})).unwrap();
    assert!(editor.capture_account_recovery(root, state.recovery_revision).is_err());
    let text_layer = editor.run("type.create", json!({"text":"Before","x":1,"y":2})).unwrap()["layer"].as_u64().unwrap();
    crate::type_tool::edit_active(&mut editor, &context).unwrap();
    let group = editor.ui.text_edit.as_ref().unwrap().session.clone();
    editor.run("type.edit", json!({"layer":text_layer,"text":"Pending","coalesce":group})).unwrap();
    let state = editor.account_project_state().unwrap();
    assert_eq!(state.revision, revision);
    assert!(state.capturable && state.unfinished_edit);
    let original_child = editor.session.active().unwrap().doc.clone();
    let draft = editor.capture_account_recovery(root, state.recovery_revision).unwrap();
    assert_eq!(editor.account_project_state(), Some(state));
    let mut restored = PhotocraftApp::new(
        Session::new(),
        Services { account_save: Some(Box::new(|_, _| panic!("recovery must not save to the account"))), ..Default::default() },
    );
    assert!(restored.start_account_recovery(Some(project), &draft[..draft.len() - 1]).is_err());
    assert!(restored.session.documents().is_empty());
    let (restored_root, _) = restored.start_account_recovery(Some(project), &draft).unwrap();
    assert_eq!(restored.session.documents().len(), 2);
    let restored_child = restored.session.active().unwrap();
    assert!(restored_child.is_dirty());
    assert_eq!(restored_child.doc.layers.len(), original_child.layers.len());
    assert_eq!(restored_child.doc.id, original_child.id);
    assert!(restored_child.path.is_none());
    assert_eq!(restored.ui.text_edit.as_ref().unwrap().layer, text_layer);
    crate::type_tool::cancel(&mut restored);
    let recovered_layer = restored.session.active().unwrap().doc.layer(photocraft_doc::LayerId(text_layer)).unwrap();
    let photocraft_doc::LayerContent::Text(text) = &recovered_layer.content else { panic!("restored text layer") };
    assert_eq!(text.text, "Before");
    menus::invoke(&mut restored, &context, "file.save", json!({})).unwrap();
    let root_state = restored.session.documents().iter().find(|tab| tab.doc.id == restored_root).unwrap();
    assert!(root_state.is_dirty());
    assert_eq!(root_state.path.as_deref(), Some(project));

    crate::type_tool::commit(&mut editor);
    menus::invoke(&mut editor, &context, "file.save", json!({})).unwrap();
    assert!(!editor.session.active().unwrap().is_dirty());
    menus::invoke(&mut editor, &context, "file.close", json!({})).unwrap();
    let state = editor.account_project_state().unwrap();
    assert_eq!(state.document, root);
    assert!(state.revision > revision && state.dirty && state.capturable && state.autosave_eligible);
    let before_discard = editor.capture_account_recovery(root, state.recovery_revision).unwrap();

    editor.run("layer.smartObjects.editContents", json!({"layer":smart_layer.0})).unwrap();
    editor.run("layer.new.layer", json!({"name":"Discard this edit"})).unwrap();
    menus::invoke(&mut editor, &context, "file.close", json!({})).unwrap();
    answer_unsaved(&mut editor, &context, "cancel");
    assert_eq!(editor.session.documents().len(), 2);
    menus::invoke(&mut editor, &context, "file.close", json!({})).unwrap();
    answer_unsaved(&mut editor, &context, "dontSave");
    assert_eq!(editor.session.documents().len(), 1);
    let after = editor.account_project_state().unwrap();
    assert_eq!(after.revision, state.revision);
    assert_eq!(editor.capture_account_recovery(root, after.recovery_revision).unwrap(), before_discard);
}

#[test]
fn account_operation_uses_the_native_layer_identity_and_protects_active_edits() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    let live = editor.session.active().unwrap();
    let document = live.doc.id;
    let layer = live.active_layer.unwrap();
    let state = editor.execute_account_operation(document, None, "document.inspect", json!({})).unwrap();
    let layer_id = layer.0.to_string();
    assert!(state["layers"].as_array().unwrap().iter().any(|entry| entry["id"].as_str() == Some(layer_id.as_str())));
    let rename = json!({"layerId":layer_id,"name":" Approved rename "});
    assert!(editor.execute_account_operation(document, Some("Pictures/Other.pcraft"), "layer.rename", rename.clone()).is_err());
    assert!(editor.execute_account_operation(document, None, "layer.delete", rename.clone()).is_err());
    editor.execute_account_operation(document, None, "layer.rename", rename.clone()).unwrap();
    assert_eq!(editor.session.active().unwrap().doc.layer(layer).unwrap().name, "Approved rename");

    let ctx = egui::Context::default();
    editor.set_account_editor_context(&ctx);
    editor.layers_rename = Some(layer);
    let state = editor.account_project_state().unwrap();
    assert!(state.unfinished_edit && !state.capturable && !state.autosave_eligible);
    assert!(editor.request_account_close(true).is_err());
    assert!(editor.execute_account_operation(document, None, "layer.rename", rename).unwrap_err().contains("Finish the active"));
    editor.layers_rename = None;
    assert!(!editor.account_project_state().unwrap().unfinished_edit);

    editor.run("type.create", json!({"text":"Human edit","x":1,"y":1})).unwrap();
    crate::type_tool::edit_active(&mut editor, &ctx).unwrap();
    let changed = json!({"layerId":layer.0.to_string(),"name":"Blocked rename"});
    assert!(editor.execute_account_operation(document, None, "layer.rename", changed).unwrap_err().contains("Finish the active"));
    assert_eq!(editor.session.active().unwrap().doc.layer(layer).unwrap().name, "Approved rename");
}

#[test]
fn account_open_creates_a_clean_untitled_document_through_file_new() {
    let mut editor = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    let (id, revision) = editor.start_account_document(None, Some(json!({"width": 32, "height": 24}))).unwrap();
    let live = editor.session.active().unwrap();
    assert_eq!(live.doc.id, id);
    assert_eq!(live.revision, revision);
    assert!(live.path.is_none());
    assert_eq!(live.doc.size, photocraft_geom::Size::new(32, 24));
    assert!(!editor.has_unsaved_work());
}

#[test]
fn account_recovery_round_trips_layers_as_unsaved_without_changing_the_live_editor() {
    let mut source = app();
    source.services.account_save = Some(Box::new(|_, _| panic!("recovery must not save to the account")));
    let before = identity(&source);
    let live = source.session.active().unwrap();
    let (document, size, layers) = (live.doc.id, live.doc.size, live.doc.layers.len());
    let revision = source.account_project_state().unwrap().recovery_revision;
    assert!(source.capture_account_recovery(document, revision - 1).is_err());
    let bytes = source.capture_account_recovery(document, revision).unwrap();
    assert_eq!(identity(&source), before);

    for path in [None, Some("Pictures/Layered.pcraft")] {
        let mut recovered = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
        assert!(recovered.start_account_recovery(path, b"invalid").is_err());
        assert!(recovered.start_account_recovery(Some("../wrong.pcraft"), &bytes).is_err());
        assert!(recovered.session.documents().is_empty());
        let admitted = recovered.start_account_recovery(path, &bytes).unwrap();
        let active = recovered.session.active().unwrap();
        assert_eq!(admitted, (active.doc.id, active.revision));
        assert_eq!(active.doc.size, size);
        assert_eq!(active.doc.layers.len(), layers);
        assert_eq!(active.path.as_deref(), path);
        assert!(active.is_dirty());
        assert!(recovered.start_account_recovery(None, &bytes).is_err());
    }
}

#[test]
fn account_recovery_restores_pending_type_and_its_native_cancel_baseline() {
    let mut source = app();
    source.services.account_save = Some(Box::new(|_, _| Ok(())));
    let layer = source.run("type.create", json!({"text":"Before","x":1,"y":2})).unwrap()["layer"].as_u64().unwrap();
    let ctx = source.ctx().clone();
    crate::type_tool::edit_active(&mut source, &ctx).unwrap();
    let key = source.ui.text_edit.as_ref().unwrap().session.clone();
    source.run("type.edit", json!({"layer":layer,"text":"Pending","coalesce":key})).unwrap();
    let state = source.account_project_state().unwrap();
    assert!(state.dirty && state.capturable);
    let bytes = source.capture_account_recovery(state.document, state.recovery_revision).unwrap();
    assert_eq!(source.account_project_state(), Some(state));
    assert!(source.ui.text_edit.is_some());

    let mut restored = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    restored.start_account_recovery(None, &bytes).unwrap();
    assert_eq!(restored.ui.text_edit.as_ref().unwrap().layer, layer);
    let text = |app: &PhotocraftApp| {
        let doc = &app.session.active().unwrap().doc;
        let photocraft_doc::LayerContent::Text(text) = &doc.layer(photocraft_doc::LayerId(layer)).unwrap().content else {
            panic!("Expected editable text layer");
        };
        text.text.clone()
    };
    assert_eq!(text(&restored), "Pending");
    crate::type_tool::cancel(&mut restored);
    assert_eq!(text(&restored), "Before");
    assert!(restored.ui.text_edit.is_none());
    assert_eq!(text(&source), "Pending");
}

#[test]
fn account_autosave_captures_only_the_exact_named_edit_without_a_dialog_or_action_step() {
    let mut source = app();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let writes = requests.clone();
    source.services.account_save = Some(Box::new(move |request, _| {
        writes.borrow_mut().push(request.clone());
        Ok(())
    }));
    let path = "Pictures/Layered.pcraft";
    let state = source.account_project_state().unwrap();
    assert!(!source.begin_account_autosave(state.document, state.revision, path).unwrap(), "an untitled document needs an explicit Save");
    source.session.active_mut().unwrap().path = Some(path.into());
    let layer = source.run("type.create", json!({"text":"Before","x":1,"y":2})).unwrap()["layer"].as_u64().unwrap();
    let ctx = source.ctx().clone();
    crate::type_tool::edit_active(&mut source, &ctx).unwrap();
    let key = source.ui.text_edit.as_ref().unwrap().session.clone();
    source.run("type.edit", json!({"layer":layer,"text":"Pending","coalesce":key})).unwrap();
    let typing = source.account_project_state().unwrap();
    assert!(typing.capturable && !typing.autosave_eligible);
    assert!(!source.begin_account_autosave(typing.document, typing.revision, path).unwrap());
    assert!(source.ui.text_edit.is_some());
    crate::type_tool::commit(&mut source);
    let current = source.account_project_state().unwrap();
    let journal = source.session.journal.len();
    assert!(!source.begin_account_autosave(current.document, current.revision - 1, path).unwrap());
    assert!(!source.begin_account_autosave(current.document, current.revision, "Pictures/Other.pcraft").unwrap());
    assert!(source.begin_account_autosave(current.document, current.revision, path).unwrap());
    assert!(!source.file_dialog_open());
    assert_eq!(source.session.journal.len(), journal);
    let request = requests.borrow().first().unwrap().clone();
    assert_eq!((request.document, request.revision, request.path.as_str()), (current.document, current.revision, path));
    assert!(source.session.active().unwrap().is_dirty());
    assert!(!source.begin_account_autosave(current.document, current.revision, path).unwrap());
    assert_eq!(requests.borrow().len(), 1);
    source.finish_account_save(&request, Ok(()), &egui::Context::default()).unwrap();
    assert!(!source.session.active().unwrap().is_dirty());
}

#[test]
fn account_session_pause_checks_the_reviewed_revision_and_pending_native_work() {
    let mut source = app();
    source.services.account_save = Some(Box::new(|_, _| Ok(())));
    let current = source.account_project_state().unwrap();
    let check =
        |app: &PhotocraftApp, state: crate::AccountProjectState| app.check_account_pause(state.document, state.revision, state.dirty, state.unfinished_edit);
    assert!(check(&source, current).is_ok(), "the exact reviewed dirty revision can be held");
    assert!(check(&source, crate::AccountProjectState { dirty: false, ..current }).is_err());
    source.run("layer.new.layer", json!({})).unwrap();
    assert!(check(&source, current).is_err(), "a later edit invalidates the review");
    let path = "Pictures/Layered.pcraft";
    source.session.active_mut().unwrap().path = Some(path.into());
    let current = source.account_project_state().unwrap();
    assert!(source.begin_account_autosave(current.document, current.revision, path).unwrap());
    assert!(check(&source, current).is_err(), "a pending save cannot be frozen");
}

#[test]
fn account_session_save_requires_review_and_can_commit_an_ordinary_type_edit() {
    let mut source = app();
    let request = Rc::new(RefCell::new(None));
    let received = request.clone();
    source.services.account_save = Some(Box::new(move |ticket, _| {
        *received.borrow_mut() = Some(ticket.clone());
        Ok(())
    }));
    let layer = source.run("type.create", json!({"text":"Before","x":1,"y":2})).unwrap()["layer"].as_u64().unwrap();
    let ctx = source.ctx().clone();
    crate::type_tool::edit_active(&mut source, &ctx).unwrap();
    let key = source.ui.text_edit.as_ref().unwrap().session.clone();
    source.run("type.edit", json!({"layer":layer,"text":"Reviewed","coalesce":key})).unwrap();
    let current = source.account_project_state().unwrap();
    let path = "Pictures/Reviewed.pcraft";
    assert!(!source.begin_account_session_save(current.document, current.revision - 1, path).unwrap());
    assert!(source.ui.text_edit.is_some());
    assert!(source.begin_account_session_save(current.document, current.revision, path).unwrap());
    assert!(source.ui.text_edit.is_none());
    assert!(source.session.active().unwrap().is_dirty());
    let save = request.borrow().clone().unwrap();
    assert_eq!(save.document, current.document);
    assert_eq!(save.path, path);
    source.finish_account_save(&save, Ok(()), &egui::Context::default()).unwrap();
    assert!(!source.session.active().unwrap().is_dirty());
}

#[test]
fn account_save_captures_real_layered_bytes_and_adopts_only_the_confirmed_revision() {
    let mut app = app();
    let out = Rc::new(RefCell::new(None));
    let receipt = out.clone();
    app.services.account_save = Some(Box::new(move |request, bytes| {
        *receipt.borrow_mut() = Some((request.clone(), bytes));
        Ok(())
    }));
    let ctx = egui::Context::default();
    let path = "Projects/Layered.pcraft";
    let initial = identity(&app);
    let value = menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path":path})).unwrap();
    assert_eq!(value["pending"], true);
    assert_eq!(identity(&app), initial);
    let (request, bytes) = out.borrow_mut().take().unwrap();
    let decoded = photocraft_io::import("Layered.pcraft", &bytes).unwrap();
    let captured = app.session.active().unwrap();
    assert_eq!(decoded.document.layers.len(), captured.doc.layers.len());
    assert_eq!(decoded.document.size, captured.doc.size);
    assert!(app.save_as(Some(path.into())).is_err());
    let mut foreign = request.clone();
    foreign.ticket += 1;
    assert!(app.finish_account_save(&foreign, Ok(()), &ctx).is_err());
    let mut other_path = request.clone();
    other_path.path = "Projects/Other.pcraft".into();
    assert!(app.finish_account_save(&other_path, Ok(()), &ctx).is_err());

    app.run("layer.new.layer", json!({})).unwrap();
    app.finish_account_save(&request, Ok(()), &ctx).unwrap();
    let saved = app.session.active().unwrap();
    assert_eq!(saved.doc.id, request.document);
    assert_eq!(saved.path.as_deref(), Some(path));
    assert_eq!(saved.doc.name, "Layered.pcraft");
    assert_eq!(saved.saved_revision, request.revision);
    assert!(saved.is_dirty());
    assert_eq!(saved.doc.layers.len(), decoded.document.layers.len() + 1);
    assert!(app.finish_account_save(&request, Ok(()), &ctx).is_err());
}

#[test]
fn failed_account_save_retains_the_committed_binding_and_allows_a_new_ticket() {
    let mut app = app();
    app.save_as(Some("Projects/Original.pcraft".into())).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    let before = identity(&app);
    let out = Rc::new(RefCell::new(None));
    let receipt = out.clone();
    app.services.account_save = Some(Box::new(move |request, _| {
        *receipt.borrow_mut() = Some(request.clone());
        Ok(())
    }));
    let ctx = egui::Context::default();
    assert!(app.save_as(Some("../Outside.pcraft".into())).is_err());
    assert!(app.save_as(Some("Projects/Flat.psd".into())).is_err());
    assert!(out.borrow().is_none());
    let path = Some("Projects/Recovered.pcraft".into());
    app.save_as(path.clone()).unwrap();
    let failed = out.borrow().clone().unwrap();
    assert!(app.finish_account_save(&failed, Err("Write conflict".into()), &ctx).is_err());
    assert_eq!(identity(&app), before);
    app.save_as(path).unwrap();
    let retry = out.borrow().clone().unwrap();
    assert_ne!(retry.ticket, failed.ticket);
    assert!(app.finish_account_save(&failed, Ok(()), &ctx).is_err());
    app.finish_account_save(&retry, Ok(()), &ctx).unwrap();
    assert_eq!(app.session.active().unwrap().path.as_deref(), Some("Projects/Recovered.pcraft"));
}

#[test]
fn save_settings_share_only_the_open_documents_native_cache() {
    let mut app = app();
    let first = app.save_settings().io_options().pcraft_cache.unwrap();
    assert_eq!(Some(&first), app.session.pcraft_cache(app.session.active().unwrap().doc.id));
    assert_eq!(first, app.save_settings().io_options().pcraft_cache.unwrap());
    app.run("file.new", json!({"width": 2, "height": 2})).unwrap();
    assert_ne!(first, app.save_settings().io_options().pcraft_cache.unwrap());
}

#[test]
fn new_document_psd_and_subsequent_save_as_adopt_the_written_file_name() {
    for depth in [8, 16, 32] {
        let mut app = app();
        app.run("file.new", json!({"width": 4, "height": 4, "depth": depth, "name": "Untitled-1"})).unwrap();
        app.run("layer.new.layer", json!({})).unwrap();
        let bytes = Rc::new(RefCell::new(Vec::new()));
        let written = bytes.clone();
        app.services.write = Some(Box::new(move |_, data| {
            *written.borrow_mut() = data.to_vec();
            Ok(())
        }));
        let id = app.session.active().unwrap().doc.id;
        let revision = app.session.active().unwrap().revision;
        let ctx = app.ctx().clone();
        menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "作品/My image.PSD"})).unwrap();
        assert_eq!(identity(&app), ("My image.PSD".into(), Some("作品/My image.PSD".into()), revision, revision));
        assert_eq!(app.session.active().unwrap().doc.id, id);
        let reopened = photocraft_io::import("My image.PSD", &bytes.borrow()).unwrap();
        assert_eq!(reopened.document.size, app.session.active().unwrap().doc.size);
        assert_eq!(reopened.document.depth.bits(), depth);
        menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "作品/次の画像.psd"})).unwrap();
        assert_eq!(app.session.active().unwrap().doc.name, "次の画像.psd");
        menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
        assert_eq!(app.session.active().unwrap().path.as_deref(), Some("作品/次の画像.psd"));
        app.open_bytes("existing.psd", &bytes.borrow()).unwrap();
        let id = app.active_doc_id().unwrap();
        assert_eq!(app.session.active().unwrap().doc.name, "existing.psd");
        app.save_as(Some("renamed existing.psd".into())).unwrap();
        assert_eq!(app.active_doc_id().unwrap(), id);
        assert_eq!(app.session.active().unwrap().doc.name, "renamed existing.psd");
    }
}

/// It opens with a linear profile, which the file cannot hold but its samples imply. Any other profile would be lost.
#[test]
fn an_opened_float_map_saves_over_its_own_file() {
    for (magic, channels) in [("PF", 3), ("Pf", 1)] {
        let mut app = app();
        let samples = [0.25f32, 1.5].repeat(2 * channels);
        let file = [format!("{magic}\n2 2\n-1.0\n").into_bytes(), samples.iter().flat_map(|v| v.to_le_bytes()).collect()].concat();
        app.open_bytes("map.pfm", &file).unwrap();
        let mut doc = photocraft_doc::Document::clone(&app.session.active().unwrap().doc);
        assert!(doc.icc_profile.is_some() && crate::saves_flat_in_place(&doc, "map.pfm"), "{magic}");
        doc.icc_profile = doc.icc_profile.map(|profile| std::sync::Arc::new([profile.as_slice(), &[0]].concat()));
        assert!(!crate::saves_flat_in_place(&doc, "map.pfm"), "{magic}: another profile");
    }
}

#[test]
fn byte_opened_renamed_native_file_records_its_suggested_name_portably() {
    let mut app = app();
    let bytes = Rc::new(RefCell::new(Vec::new()));
    let written = bytes.clone();
    app.services.write = Some(Box::new(move |_, data| {
        *written.borrow_mut() = data.to_vec();
        Ok(())
    }));
    app.save_as(Some("stored-title.pcraft".into())).unwrap();
    let native = bytes.borrow().clone();

    app.open_bytes("renamed-file.pcraft", &native).unwrap();
    assert_eq!(app.session.active().unwrap().doc.name, "renamed-file.pcraft", "the imported document uses the opened file name");
    assert_eq!(app.session.active().unwrap().source_filename.as_deref(), Some("renamed-file.pcraft"));
    assert_eq!(app.save_as_record("copies/renamed-file.pcraft"), json!({"folder": "copies", "extension": "pcraft"}));
    assert_eq!(app.save_as_record("copies/custom-name.pcraft"), json!({"path": "copies/custom-name.pcraft"}));
}

#[test]
fn adopted_save_replaces_byte_source_name_before_later_detachment() {
    let files = std::sync::Arc::new(craft::host::ScriptedFiles::held());
    let mut app = app_over(Some(files.clone()));
    let bytes = Rc::new(RefCell::new(Vec::new()));
    let written = bytes.clone();
    app.services.write = Some(Box::new(move |_, data| {
        *written.borrow_mut() = data.to_vec();
        Ok(())
    }));
    app.save_as(Some("seed.pcraft".into())).unwrap();
    let native = bytes.borrow().clone();
    app.open_bytes("A.pcraft", &native).unwrap();
    let first = app.active_doc_id().unwrap();
    assert_eq!(app.session.active().unwrap().source_filename.as_deref(), Some("A.pcraft"));

    app.write_document("copy.pcraft".into(), &ExportSettings::default(), true).unwrap();
    assert_eq!(app.session.active().unwrap().source_filename.as_deref(), Some("A.pcraft"), "a copy does not adopt its destination");

    app.services.write = Some(Box::new(|_, _| Err("disk full".into())));
    assert!(app.save_as(Some("B.pcraft".into())).is_err());
    assert_eq!(app.session.active().unwrap().source_filename.as_deref(), Some("A.pcraft"), "a failed save does not adopt its destination");

    let written = bytes.clone();
    app.services.write = Some(Box::new(move |_, data| {
        *written.borrow_mut() = data.to_vec();
        Ok(())
    }));
    app.save_as(Some("B.pcraft".into())).unwrap();
    assert_eq!(app.session.active().unwrap().source_filename, None);
    assert_eq!(app.session.active().unwrap().path.as_deref(), Some("B.pcraft"));

    app.run("file.new", json!({"width": 4, "height": 4, "name": "Other"})).unwrap();
    app.save_as(Some("B.pcraft".into())).unwrap();
    let first_index = app.session.documents().iter().position(|st| st.doc.id == first).unwrap();
    app.session.set_active(first_index);
    let st = app.session.active().unwrap();
    assert_eq!(st.path, None, "the other document saved over B");
    assert_eq!(st.doc.name, "B.pcraft");
    assert_eq!(st.source_filename, None);
    assert_eq!(app.save_as_record("copies/B.pcraft"), json!({"folder": "copies", "extension": "pcraft"}));

    let ctx = app.ctx().clone();
    menus::invoke(&mut app, &ctx, "file.saveAs", json!({})).unwrap();
    let request = files.requests().pop().expect("Save As picker request");
    assert_eq!(request.file_name.as_deref(), Some("B.psd"), "a detached document with a dotted name defaults to PSD");
    files.answer(craft::host::Picked::Cancelled).unwrap();
    app.poll_file_dialog();
}

#[test]
fn failed_encode_or_write_keeps_the_previous_name_path_and_dirty_state() {
    for saved_before in [false, true] {
        let mut app = app();
        if saved_before {
            app.save_as(Some("before.psd".into())).unwrap();
            app.run("layer.new.layer", json!({})).unwrap();
        }
        let before = identity(&app);
        app.services.write = Some(Box::new(|_, _| Err("disk full".into())));
        assert!(app.save_as(Some("after.psd".into())).is_err());
        assert_eq!(identity(&app), before);
        assert!(app.save_automation(Some("after.psd".into())).is_ok());
        app.run("layer.new.layer", json!({})).unwrap();
        let before = identity(&app);
        app.services.automation_write = Some(Box::new(|_, _| Err(photocraft_engine::EngineError::Other("denied".into()))));
        assert!(app.save_automation(Some("another.psd".into())).is_err());
        assert_eq!(identity(&app), before);
        app.services.export = Some(Box::new(|_, _, _| Err("cannot encode".into())));
        assert!(app.save_as(Some("after.psd".into())).is_err());
        assert_eq!(identity(&app), before);
    }
}

#[test]
fn lossy_openraster_save_as_keeps_a_plain_document_unsaved() {
    for source in [None, Some("source.png")] {
        let mut editor = app();
        editor.run("file.new", json!({"width": 4, "height": 4, "name": "Flat"})).unwrap();
        let written = Rc::new(RefCell::new(Vec::<(String, Vec<u8>)>::new()));
        let captured = written.clone();
        editor.services.write = Some(Box::new(move |path, bytes| {
            captured.borrow_mut().push((path.to_owned(), bytes.to_vec()));
            Ok(())
        }));
        if let Some(path) = source {
            editor.save_as(Some(path.into())).unwrap();
        }
        written.borrow_mut().clear();

        let st = editor.session.active().unwrap();
        assert!(crate::services::plain_raster(&st.doc).is_some(), "the source is one plain raster layer");
        assert_eq!(st.path.as_deref(), source, "the source is untitled or a flat PNG");
        std::sync::Arc::make_mut(editor.session.active_mut().unwrap().doc_mut()).guides.horizontal.push(2.0);
        editor.run("edit.fill", json!({"color": "#000000"})).unwrap();
        assert!(editor.session.active().unwrap().is_dirty(), "the document is dirty before the save");
        assert!(crate::services::plain_raster(&editor.session.active().unwrap().doc).is_some());
        let before = identity(&editor);
        let ctx = editor.ctx().clone();
        // Save As refuses the ORA that can't keep the guides (#26060); Save a Copy writes it.
        let refused = menus::invoke(&mut editor, &ctx, "file.saveAs", json!({"path": "copy.ora"})).unwrap_err();
        assert!(refused.contains("Save a Copy"), "{refused}");
        assert!(written.borrow().is_empty(), "the refused Save As writes nothing");
        assert_eq!(identity(&editor), before);
        let result = editor.replay_save("file.saveACopy", &json!({"path": "copy.ora"})).unwrap();
        assert!(result["warnings"].as_array().unwrap().iter().any(|warning| warning.as_str().is_some_and(|warning| warning.contains("guides"))));
        assert_eq!(identity(&editor), before, "a lossy ORA is an export, not the document's saved file");
        assert!(editor.session.active().unwrap().is_dirty(), "edits remain protected by the close prompt");
        let writes = written.borrow();
        assert_eq!(writes.len(), 1, "only the ORA output was captured");
        let (path, bytes) = &writes[0];
        assert_eq!(path, "copy.ora");
        let exported = photocraft_io::import("copy.ora", bytes).unwrap();
        assert!(exported.document.guides.horizontal.is_empty(), "the real ORA output omits the reported guide");
    }

    let mut lossless = app();
    lossless.run("file.new", json!({"width": 4, "height": 4, "name": "Flat"})).unwrap();
    assert!(crate::services::plain_raster(&lossless.session.active().unwrap().doc).is_some());
    // New documents carry XMP metadata, which OpenRaster cannot preserve.
    // Clear it so this control is genuinely lossless, like the engine fixture.
    std::sync::Arc::make_mut(lossless.session.active_mut().unwrap().doc_mut()).metadata.xmp = None;
    assert!(photocraft_engine::file_cmds::holds_at(&lossless.session.active().unwrap().doc, "lossless.ora"));
    let ctx = lossless.ctx().clone();
    menus::invoke(&mut lossless, &ctx, "file.saveAs", json!({"path": "lossless.ora"})).unwrap();
    let st = lossless.session.active().unwrap();
    assert_eq!(st.path.as_deref(), Some("lossless.ora"));
    assert!(!st.is_dirty(), "a lossless ORA save remains an in-place save");
}

#[test]
fn save_copy_and_export_keep_the_editable_document_identity() {
    let mut app = app();
    app.save_as(Some("original.psd".into())).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    let before = identity(&app);
    app.write_document("copy.psd".into(), &ExportSettings::default(), true).unwrap();
    assert_eq!(identity(&app), before);
    crate::export_dialog::replay(&mut app, &json!({"format": "png", "scale": 100, "path": "export.png"})).unwrap();
    assert_eq!(identity(&app), before);
    assert!(app.ui.status.starts_with("Exported export.png"), "{}", app.ui.status);
}

#[test]
fn web_download_and_automation_saves_use_the_same_identity_completion() {
    let mut app = app_over(Some(std::sync::Arc::new(craft::host::ScriptedFiles::answering([craft::host::Picked::Paths(vec!["Untitled-1.psd".into()])]))));
    app.save_as(None).unwrap();
    app.poll_file_dialog();
    assert_eq!(app.session.active().unwrap().doc.name, "Untitled-1.psd");
    app.save_automation(Some("保存/agent save.psd".into())).unwrap();
    assert_eq!(app.session.active().unwrap().doc.name, "agent save.psd");
}

/// Save As to a flat format never replaces the layered original. A flat file that can't keep the
/// layers is refused (#26060); one that keeps a flat document living in a layered file is written
/// as a copy. Either way the document keeps its file, so Save still writes the layered original
/// and the edits stay unsaved (#2550).
#[test]
fn save_as_flat_keeps_the_layered_original() {
    // A layered document, and a one-layer one (the issue's case: the dialog offered a JPEG).
    for layered in [true, false] {
        let mut app = app();
        let ctx = app.ctx().clone();
        if !layered {
            app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-2", "background": "white"})).unwrap();
        }
        let written = Rc::new(RefCell::new(Vec::new()));
        let w = written.clone();
        app.services.write = Some(Box::new(move |path, _| {
            w.borrow_mut().push(path.to_string());
            Ok(())
        }));
        menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "art.psd"})).unwrap();
        app.run("edit.fill", json!({"color": "#000000"})).unwrap();
        let before = identity(&app);
        for flat in ["art.jpg", "art.png"] {
            // A JPEG Options answer, so the JPEG doesn't wait on the prompt.
            let saved = menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": flat, "jpegFormat": "baseline"}));
            assert_eq!(saved.is_err(), layered, "{flat}: only the layered document is refused: {saved:?}");
            assert!(saved.err().is_none_or(|refused| refused.contains("Save a Copy")), "{flat}");
            assert_eq!(identity(&app), before, "{flat}, layered: {layered}");
        }
        menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
        let copies: &[&str] = if layered { &[] } else { &["art.jpg", "art.png"] };
        assert_eq!(*written.borrow(), [&["art.psd"][..], copies, &["art.psd"][..]].concat());
        let st = app.session.active().unwrap();
        assert_eq!(st.saved_revision, st.revision);
    }
    // An untitled layered document refused a JPEG is still untitled and unsaved.
    let mut app = app();
    let written = Rc::new(RefCell::new(Vec::new()));
    let w = written.clone();
    app.services.write = Some(Box::new(move |path, _| {
        w.borrow_mut().push(path.to_string());
        Ok(())
    }));
    let ctx = app.ctx().clone();
    let before = identity(&app);
    let refused = menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "flat.jpg", "jpegFormat": "baseline"})).unwrap_err();
    assert!(refused.contains("Save a Copy"), "{refused}");
    assert!(written.borrow().is_empty());
    assert_eq!(identity(&app), before);
}

/// A flat document that isn't in a layered file becomes the flat file it is saved as, as before.
#[test]
fn save_as_flat_retargets_a_flat_document() {
    let mut app = app();
    app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-2"})).unwrap();
    app.save_as(Some("shot.png".into())).unwrap();
    assert_eq!(app.session.active().unwrap().path.as_deref(), Some("shot.png"));
    app.save_as(Some("shot.jpg".into())).unwrap();
    // JPEG Options asks first; OK writes.
    let ctx = app.ctx().clone();
    crate::format_prompts::confirm(&mut app, &ctx);
    let st = app.session.active().unwrap();
    assert_eq!((st.doc.name.as_str(), st.path.as_deref()), ("shot.jpg", Some("shot.jpg")));
    assert_eq!(st.saved_revision, st.revision);
}

/// `app.save` (control channel, MCP bridge) to a flat format is a copy, as in the headless server
/// (#1547); only a layered format becomes the document's file (#2579).
#[test]
fn automation_flat_save_is_a_copy() {
    let mut app = app();
    let before = identity(&app);
    for flat in ["flat.png", "flat.jpg", "flat.tif"] {
        app.save_automation(Some(flat.into())).unwrap();
        assert_eq!(identity(&app), before, "{flat}");
    }
    app.save_automation(Some("layers.psd".into())).unwrap();
    let st = app.session.active().unwrap();
    assert_eq!((st.doc.name.as_str(), st.path.as_deref()), ("layers.psd", Some("layers.psd")));
    assert_eq!(st.saved_revision, st.revision);
}

/// Preferences › File Handling › Save Full-Size Composite in .pcraft Files reaches the exporter
/// of Save As, Save and automation saves, and is off by default.
#[test]
fn full_composite_preference_reaches_the_exporter() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut app = app();
    assert!(!app.save_settings().pcraft_full_composite, "off by default");
    let log = seen.clone();
    app.services.export = Some(Box::new(move |_, _, settings: &ExportSettings| {
        log.borrow_mut().push(settings.io_options().pcraft_full_composite);
        Ok((b"out".to_vec(), Vec::new()))
    }));
    let ctx = app.ctx().clone();
    for value in [true, false] {
        app.run("prefs.set", json!({"path": "fileHandling.pcraftFullComposite", "value": value})).unwrap();
        seen.borrow_mut().clear();
        menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": format!("{value}.pcraft")})).unwrap();
        menus::invoke(&mut app, &ctx, "file.save", json!({})).unwrap();
        app.save_automation(Some(format!("{value} agent.pcraft"))).unwrap();
        assert_eq!(*seen.borrow(), [value; 3], "{value}");
    }
}

/// #2399: Save and Save As start at the opened file's own encoding: a JPEG's estimated quality,
/// a WebP lossy (at its quality) or lossless; a new document keeps the codec defaults.
#[test]
fn save_settings_start_at_the_opened_files_encoding() {
    use photocraft_codecs::{ChannelLayout, EncodeOptions, Format, Image, SampleType};
    let px: Vec<u8> = (0..32u32 * 24).flat_map(|i| [(i * 3) as u8, (i / 32 * 9) as u8, (i % 97) as u8]).collect();
    let img = Image::from_raw(32, 24, ChannelLayout::Rgb, SampleType::U8, px).unwrap();
    let mut app = app();
    assert_eq!(app.save_settings().jpeg_quality, None);
    assert!(app.save_settings().webp_lossless);

    let jpeg = photocraft_codecs::encode(&img, Format::Jpeg, &EncodeOptions { jpeg_quality: 65, ..Default::default() }).unwrap();
    app.open_bytes("photo.jpg", &jpeg).unwrap();
    let q = app.save_settings().jpeg_quality.unwrap();
    assert!(q.abs_diff(65) <= 2, "estimated {q}");

    let lossy = photocraft_codecs::encode(&img, Format::WebP, &EncodeOptions { webp_lossless: false, webp_quality: 80, ..Default::default() }).unwrap();
    app.open_bytes("photo.webp", &lossy).unwrap();
    let s = app.save_settings();
    assert!(!s.webp_lossless);
    assert!(s.webp_quality.unwrap().abs_diff(80) <= 2, "{:?}", s.webp_quality);

    let lossless = photocraft_codecs::encode(&img, Format::WebP, &EncodeOptions::default()).unwrap();
    app.open_bytes("art.webp", &lossless).unwrap();
    assert!(app.save_settings().webp_lossless);
}

/// The names of the active document's History panel snapshots.
fn snapshots(app: &PhotocraftApp) -> Vec<String> {
    app.session.active().unwrap().snapshots().iter().map(|s| s.name.clone()).collect()
}

/// History Options › Automatically Create New Snapshot When Saving (#2966) through the desktop
/// save path: a save adds one snapshot, saving again unchanged adds none, Save a Copy adds none.
#[test]
fn a_save_adds_one_snapshot_and_a_copy_none() {
    let mut app = app();
    app.run("history.options", json!({"automaticallyCreateNewSnapshotWhenSaving": true})).unwrap();
    let before = snapshots(&app).len();
    app.save_as(Some("saved.psd".into())).unwrap();
    assert_eq!(snapshots(&app).len(), before + 1, "the save adds a snapshot");
    let st = app.session.active().unwrap();
    assert!(std::sync::Arc::ptr_eq(&st.snapshots().last().unwrap().doc, &st.doc), "of the document as saved");
    app.save_as(Some("saved.psd".into())).unwrap();
    assert_eq!(snapshots(&app).len(), before + 1, "saving an unchanged document adds no duplicate");

    app.run("layer.new.layer", json!({})).unwrap();
    app.write_document("copy.psd".into(), &ExportSettings::default(), true).unwrap();
    assert_eq!(snapshots(&app).len(), before + 1, "Save a Copy adds none");
    app.save_as(Some("saved.psd".into())).unwrap();
    assert_eq!(snapshots(&app).len(), before + 2);
}

/// A background save that finishes while another document is active snapshots the document it
/// saved, not the active one.
#[test]
fn a_background_save_snapshots_its_own_document() {
    let mut app = app();
    app.run("history.options", json!({"automaticallyCreateNewSnapshotWhenSaving": true})).unwrap();
    let (saved_doc, revision) = {
        let st = app.session.active().unwrap();
        (st.doc.id, st.revision)
    };
    let saved_snaps = snapshots(&app).len();
    app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-2"})).unwrap();
    let active = app.active_doc_id().unwrap();
    assert_ne!(active, saved_doc);
    let active_snaps = snapshots(&app).len();
    // What jobs_ui does when the save job of `saved_doc` ends.
    app.saved(saved_doc, revision, "background.psd", &[], false);
    assert_eq!(app.active_doc_id(), Ok(active), "the active document stays active");
    assert_eq!(snapshots(&app).len(), active_snaps, "the active document gets no snapshot");
    let st = app.session.documents().iter().find(|st| st.doc.id == saved_doc).unwrap();
    assert_eq!(st.snapshots().len(), saved_snaps + 1, "the saved document gets one");
    assert_eq!(st.path.as_deref(), Some("background.psd"));
}

/// A browser download is only requested: the document takes the name but keeps its unsaved
/// changes, so the leave-page guard stays armed (#4962). A confirmed write still saves it.
#[test]
fn unconfirmed_download_names_the_document_but_keeps_it_unsaved() {
    assert_eq!(crate::saved_revision_after_write(true, 7, 3), 7);
    assert_eq!(crate::saved_revision_after_write(false, 7, 3), 3);
    let mut app = app();
    app.services.write_unconfirmed = true;
    let (_, _, revision, saved) = identity(&app);
    app.save_as(Some("download.psd".into())).unwrap();
    assert_eq!(identity(&app), ("download.psd".into(), Some("download.psd".into()), revision, saved));
    assert!(app.session.active().unwrap().is_dirty());
    assert!(app.has_unsaved_work());
    app.services.write_unconfirmed = false;
    app.save_as(Some("download.psd".into())).unwrap();
    assert!(!app.has_unsaved_work());
}

#[test]
fn account_canvas_flip_and_export_use_native_pixels_and_a_single_undo() {
    use photocraft_codecs::{ChannelLayout, Format, Image, SampleType, decode};
    let pixels: Vec<u8> = (0..1026u32).flat_map(|i| [(i % 251) as u8, (i / 513 * 255) as u8, (i % 41) as u8]).collect();
    let image = Image::from_raw(513, 2, ChannelLayout::Rgb, SampleType::U8, pixels).unwrap();
    let input = photocraft_codecs::encode(&image, Format::Png, &Default::default()).unwrap();
    let mut editor = PhotocraftApp::new(
        Session::new(),
        Services { import: app().services.import.take(), account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() },
    );
    editor.start_account_import("Sample.png", &input).unwrap();
    let (id, revision) = editor.finish_account_import().unwrap().unwrap();
    let original = identity(&editor);
    let initial = json!({"revision": revision.to_string()});
    let (summary, bytes) = editor.capture_account_png(id, None, &initial).unwrap();
    assert_eq!(summary, json!({"revision": revision.to_string(), "width": 513, "height": 2}));
    assert_eq!(identity(&editor), original);
    let baseline = decode(&bytes).unwrap();
    assert_eq!((baseline.width(), baseline.height()), (513, 2));
    let stride = baseline.data().len() / (513 * 2);
    let mut expected = Vec::new();
    for row in baseline.data().chunks_exact(513 * stride) {
        for pixel in row.chunks_exact(stride).rev() {
            expected.extend_from_slice(pixel);
        }
    }
    assert_ne!(expected.as_slice(), baseline.data());
    let edit = editor.execute_account_operation(id, None, "image.flip_horizontal", initial.clone()).unwrap();
    let current = identity(&editor);
    assert_ne!(current.2, revision);
    assert_eq!(edit, json!({"revision":current.2.to_string(),"width":513,"height":2}));
    assert!(editor.execute_account_operation(id, None, "image.flip_horizontal", initial.clone()).is_err());
    assert!(editor.capture_account_png(id, None, &initial).is_err());
    let (receipt, bytes) = editor.capture_account_png(id, None, &json!({"revision":current.2.to_string()})).unwrap();
    assert_eq!(receipt, edit);
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let flipped = decode(&bytes).unwrap();
    assert_eq!((flipped.width(), flipped.height()), (513, 2));
    assert_eq!(flipped.data(), expected.as_slice());
    assert_eq!(identity(&editor), current);
    assert_eq!(current.1, None);
    assert_eq!(current.3, original.3);
    assert!(editor.session.active().unwrap().is_dirty());
    editor.run("edit.undo", json!({})).unwrap();
    let restored = json!({"revision":identity(&editor).2.to_string()});
    let (_, bytes) = editor.capture_account_png(id, None, &restored).unwrap();
    assert_eq!(decode(&bytes).unwrap().data(), baseline.data());
    assert_eq!(identity(&editor).1, None);
}

fn assert_account_canvas_blocked(editor: &mut PhotocraftApp, id: photocraft_doc::DocId, path: Option<&str>, args: serde_json::Value) {
    let before = identity(editor);
    assert!(editor.capture_account_png(id, path, &args).is_err());
    assert!(editor.execute_account_operation(id, path, "image.flip_horizontal", args).is_err());
    assert_eq!(identity(editor), before);
}

#[test]
fn account_canvas_requires_the_exact_binding_and_revision_only() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    let state = editor.account_project_state().unwrap();
    let revision = state.revision.to_string();
    let args = json!({"revision":revision});
    let id = state.document;
    assert_account_canvas_blocked(&mut editor, photocraft_doc::DocId(id.0.wrapping_add(1)), None, args.clone());
    assert_account_canvas_blocked(&mut editor, id, Some("Pictures/Other.pcraft"), args.clone());
    for invalid in [
        json!(null),
        json!({}),
        json!({"revision":state.revision}),
        json!({"revision":format!("0{revision}")}),
        json!({"revision":revision,"path":"Output.png"}),
        json!({"revision":revision,"format":"jpeg"}),
    ] {
        assert_account_canvas_blocked(&mut editor, id, None, invalid);
    }
    assert!(editor.execute_account_operation(id, None, "image.imageRotation.flipCanvasHorizontal", args.clone()).is_err());
    editor.services.account_save = None;
    assert_account_canvas_blocked(&mut editor, id, None, args);
}

#[test]
fn account_canvas_never_finishes_a_human_edit_or_runs_during_a_save() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    let path = "Pictures/Design.pcraft";
    editor.session.active_mut().unwrap().path = Some(path.into());
    let state = editor.account_project_state().unwrap();
    let args = json!({"revision":state.revision.to_string()});
    editor.set_account_editor_context(&egui::Context::default());
    let layer = editor.session.active().unwrap().active_layer.unwrap();
    editor.layers_rename = Some(layer);
    assert!(editor.account_project_state().unwrap().unfinished_edit);
    assert_account_canvas_blocked(&mut editor, state.document, Some(path), args.clone());
    assert_eq!(editor.layers_rename, Some(layer));
    editor.layers_rename = None;
    editor.capture_account_png(state.document, Some(path), &args).unwrap();
    assert!(editor.begin_account_autosave(state.document, state.revision, path).unwrap());
    assert!(editor.account_project_state().unwrap().operation_pending);
    assert_account_canvas_blocked(&mut editor, state.document, Some(path), args);
}

#[test]
fn account_canvas_blocks_an_oversized_side_before_edit_or_encoding() {
    let mut editor = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    editor.run("file.new", json!({"width":4097,"height":1,"name":"Wide"})).unwrap();
    let state = editor.account_project_state().unwrap();
    assert_account_canvas_blocked(&mut editor, state.document, None, json!({"revision":state.revision.to_string()}));
}

#[test]
fn the_linked_photo_tools_observe_native_edits_and_refuse_stale_or_out_of_scope_batches() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    let state = editor.account_project_state().unwrap();
    let id = state.document;
    let revision = state.revision.to_string();
    let call = |rev: &str, name: &str, args: serde_json::Value| json!({"revision":rev,"name":name,"arguments":args});
    let list = editor.execute_linked_tool(id, None, call(&revision, "command_list", json!({"id":"layer.new.layer"}))).unwrap();
    assert_eq!(list["result"][0]["id"], "layer.new.layer");
    let initial = editor.execute_linked_tool(id, None, call(&revision, "doc_inspect", json!({}))).unwrap();
    let steps = json!([{"id":"layer.new.layer","params":{"name":"Agent sky"}},{"id":"file.closeAll"}]);
    assert!(editor.execute_linked_tool(id, None, call(&revision, "command_batch", json!({"steps":steps}))).is_err());
    assert_eq!(editor.execute_linked_tool(id, None, call(&revision, "doc_inspect", json!({}))).unwrap(), initial);
    let change = call(&revision, "command_run", steps[0].clone());
    assert!(editor.execute_linked_tool(id, Some("Pictures/Other.pcraft"), change.clone()).is_err());
    let edited = editor.execute_linked_tool(id, None, change.clone()).unwrap();
    assert_ne!(edited["revision"], revision);
    assert!(editor.execute_linked_tool(id, None, change).is_err());
    assert!(editor.session.active().unwrap().doc.walk().into_iter().any(|(_, _, l)| l.name == "Agent sky"));
    editor.run("edit.undo", json!({})).unwrap();
    assert!(!editor.session.active().unwrap().doc.walk().into_iter().any(|(_, _, l)| l.name == "Agent sky"));
    let redo = call(&identity(&editor).2.to_string(), "command_batch", json!({"steps":[{"id":"edit.redo"},{"id":"image.imageRotation.flipCanvasVertical"}]}));
    let done = editor.execute_linked_tool(id, None, redo).unwrap();
    assert_eq!(done["result"]["failed"], 0, "{done}");
    assert_eq!(done["result"]["completed"], 2);
    assert!(editor.session.active().unwrap().doc.walk().into_iter().any(|(_, _, l)| l.name == "Agent sky"));
    let current = identity(&editor).2.to_string();
    for bad in [
        json!({"id":"file.open"}),
        json!({"id":"layer.new.layer","params":{"path":"Other"}}),
        json!({"id":"edit.undo","wait":false}),
        json!({"id":"edit.undo","params":{"document":1}}),
    ] {
        assert!(editor.execute_linked_tool(id, None, call(&current, "command_run", bad)).is_err());
    }
    assert_eq!(identity(&editor).2.to_string(), current);
}

#[test]
fn account_imports_are_byte_scoped_and_exporting_a_batch_preserves_the_editor() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    let state = editor.account_project_state().unwrap();
    let id = state.document;
    let revision = state.revision.to_string();
    let (_, png) = editor.capture_account_png(id, None, &json!({"revision":revision})).unwrap();
    let place = |path: &str| json!({"name":"doc_place","revision":revision,"arguments":{"path":path}});
    let request = place("/workspace/Pictures/Layer.png");
    for name in ["/tmp/Input.png", "/workspace/Pictures/../Other.png", "/workspace/Pictures/Input.jpg"] {
        assert!(editor.import_linked_file(id, None, place(name), png.clone()).is_err());
    }
    let mut large = png.clone();
    large[16..20].copy_from_slice(&4097u32.to_be_bytes());
    assert!(editor.import_linked_file(id, None, request.clone(), large).is_err());
    assert_eq!(identity(&editor).2, state.revision);
    let placed = editor.import_linked_file(id, None, request.clone(), png.clone()).unwrap();
    assert!(editor.import_linked_file(id, None, request, png).is_err());
    let layer = placed["result"]["layer"].as_u64().unwrap();
    let define = |kind: &str| {
        json!({"name":"command_run","revision":placed["revision"],
        "arguments":{"id":"image.variables.define","params":{"defs":[{"name":"show","layer":layer,"type":kind}]}}})
    };
    assert!(editor.execute_linked_tool(id, None, define("pixelReplacement")).is_err());
    let defined = editor.execute_linked_tool(id, None, define("visibility")).unwrap();
    let read = json!({"revision":defined["revision"],"name":"doc_import_data_sets","arguments":{"path":"/workspace/Sets.csv"}});
    let sets = editor.import_linked_file(id, None, read, b"DataSet,show\nDay,true\nNight,false\n".to_vec()).unwrap();
    assert_eq!(sets["result"]["imported"], 2);
    let before = identity(&editor);
    for tool in ["doc_export_layers", "doc_export_data_sets"] {
        let export = |format: &str| json!({"revision":sets["revision"],"name":tool,"arguments":{"dir":"/workspace/Output","format":format}});
        assert!(editor.export_linked_files(id, None, export("psd")).is_err());
        let (receipt, bytes) = editor.export_linked_files(id, None, export("png")).unwrap();
        let mut rest = &bytes[..];
        let sizes = receipt["lengths"].as_array().unwrap();
        assert!(sizes.len() >= 2);
        assert_eq!(receipt["result"]["files"].as_array().unwrap().len(), sizes.len());
        for len in sizes {
            let (part, next) = rest.split_at(len.as_u64().unwrap() as usize);
            assert!(part.starts_with(b"\x89PNG\r\n\x1a\n"));
            rest = next;
        }
        assert!(rest.is_empty());
        assert_eq!(identity(&editor), before);
    }
}

#[test]
fn linked_job_cancellation_is_scoped_to_the_started_placement_and_never_cancels_a_persons_job() {
    let mut editor = app();
    editor.services.account_save = Some(Box::new(|_, _| Ok(())));
    editor.session.set_cooperative_jobs(true);
    let state = editor.account_project_state().unwrap();
    let id = state.document;
    let revision = state.revision.to_string();
    let request = |name: &str, args: serde_json::Value| json!({"name":name,"revision":revision,"arguments":args});
    let (_, png) = editor.capture_account_png(id, None, &json!({"revision":revision})).unwrap();
    let start = request("command_run", json!({"id":"file.placeEmbedded","wait":false,"params":{"path":"/workspace/Place.png","scale":50}}));
    let reply = editor.import_linked_file(id, None, start, png.clone()).unwrap();
    let own = reply["result"]["job"].as_u64().unwrap();
    let status = editor.execute_linked_tool(id, None, request("jobs_list", json!({}))).unwrap();
    assert_eq!(status["result"]["jobs"][0]["id"], own);
    assert_eq!(status["result"]["jobs"][0]["state"], "running");
    let cancel = |job: u64| request("jobs_cancel", json!({"job":job}));
    assert!(editor.execute_linked_tool(id, None, request("jobs_cancel", json!({}))).is_err());
    assert!(editor.execute_linked_tool(id, None, cancel(own + 1)).is_err());
    assert!(editor.execute_linked_tool(id, None, request("command_run", json!({"id":"layer.new.layer"}))).is_err());
    let stopped = editor.execute_linked_tool(id, None, cancel(own)).unwrap();
    assert_eq!(stopped["result"]["cancelled"], 1);
    for _ in 0..64 {
        if !editor.session.has_jobs() {
            break;
        }
        editor.session.poll_jobs();
    }
    assert!(!editor.session.has_jobs());
    assert_eq!(identity(&editor).2, state.revision);
    let photocraft_engine::jobs::Started::Job(other) = editor.session.start_place_bytes("Human.png", png, None, json!({})).unwrap() else {
        panic!("expected cooperative placement")
    };
    assert!(editor.execute_linked_tool(id, None, cancel(other.0)).is_err());
    assert!(editor.session.job(other).is_some());
    for _ in 0..10000 {
        if !editor.session.has_jobs() {
            break;
        }
        editor.session.poll_jobs();
    }
    assert!(!editor.session.has_jobs());
    assert_ne!(identity(&editor).2, state.revision);
}

#[test]
fn linked_close_only_reviews_a_clean_saved_project_and_never_drops_the_document() {
    let original = app();
    let data = photocraft_format::save_to_bytes(&original.session.active().unwrap().doc, &Default::default()).unwrap();
    let mut editor = PhotocraftApp::new(Session::new(), Services { account_save: Some(Box::new(|_, _| Ok(()))), ..Default::default() });
    let path = "Pictures/Safe.pcraft";
    editor.start_account_document(Some((path, &data)), None).unwrap();
    let id = editor.account_project_state().unwrap().document;
    let close = |rev: u64| json!({"name":"doc_close","arguments":{"index":0},"revision":rev.to_string()});
    let first = close(identity(&editor).2);
    let ready = editor.execute_linked_tool(id, Some(path), first.clone()).unwrap();
    assert_eq!(ready["result"]["readyToClose"], true);
    editor.run("layer.new.layer", json!({"name":"Unsaved"})).unwrap();
    assert!(editor.execute_linked_tool(id, Some(path), first).is_err());
    assert!(editor.execute_linked_tool(id, Some(path), close(identity(&editor).2)).is_err());
    assert!(editor.session.active().unwrap().is_dirty());
}

/// A layered Lab (or Multichannel) document saved as TIFF is written flat, so the TIFF can't hold
/// its layers: the save would be a copy, so `file.saveAs` with that path is refused (#26060) and
/// the document keeps its file and its edits stay unsaved, as for any other flat file (#2550). An RGB document's layered TIFF keeps its layers and becomes its file.
#[test]
fn save_as_tiff_is_a_copy_when_the_tiff_cant_keep_the_layers() {
    for (mode, keeps) in [("lab", false), ("rgb", true)] {
        let mut app = app();
        app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-2", "mode": mode})).unwrap();
        app.run("layer.new.layer", json!({})).unwrap();
        let ctx = app.ctx().clone();
        let before = identity(&app);
        let saved = menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "art.tif", "tiffCompression": "none", "tiffLayers": true}));
        let st = app.session.active().unwrap();
        if keeps {
            saved.unwrap();
            assert_eq!((st.path.as_deref(), st.saved_revision), (Some("art.tif"), st.revision), "{mode}");
        } else {
            // The flat TIFF would be a copy, which Save As with a path refuses (#26060).
            let message = saved.expect_err("a TIFF can't keep a Lab document's layers");
            assert!(message.contains("Save a Copy"), "{mode}: {message}");
            assert_eq!(identity(&app), before, "{mode}: the document keeps its file");
        }
    }
}

/// The Save dialog suggests the document's own TIFF only while that TIFF can keep its layers; a
/// layered RGB document converted to Lab is offered a PSD instead.
#[test]
fn save_dialog_suggests_the_tiff_only_while_it_keeps_the_layers() {
    for (lab, suggested) in [(false, "art.tif"), (true, "art.psd")] {
        let files = std::sync::Arc::new(craft::host::ScriptedFiles::new());
        let mut app = app_over(Some(files.clone()));
        let ctx = app.ctx().clone();
        menus::invoke(&mut app, &ctx, "file.saveAs", json!({"path": "art.tif", "tiffCompression": "none", "tiffLayers": true})).unwrap();
        assert_eq!(app.session.active().unwrap().path.as_deref(), Some("art.tif"));
        if lab {
            app.run("image.mode.lab", json!({})).unwrap();
        }
        let _ = app.save_as(None);
        let asked = files.requests().pop().expect("the save dialog was asked");
        assert!(asked.file_name.as_deref().is_some_and(|n| n.ends_with(suggested)), "lab: {lab}: {:?}", asked.file_name);
    }
}

/// The same through TIFF Options, as interactive Save As asks it: OK writes the parked save as a
/// copy for a layered Lab document, and as the document's file for a layered RGB one.
#[test]
fn save_as_tiff_through_tiff_options_is_a_copy_when_the_tiff_cant_keep_the_layers() {
    for (mode, keeps) in [("lab", false), ("rgb", true)] {
        let mut app = app();
        app.run("file.new", json!({"width": 4, "height": 4, "name": "Untitled-2", "mode": mode})).unwrap();
        app.run("layer.new.layer", json!({})).unwrap();
        let ctx = app.ctx().clone();
        let before = identity(&app);
        app.save_as(Some("art.tif".into())).unwrap();
        crate::format_prompts::confirm(&mut app, &ctx);
        let st = app.session.active().unwrap();
        if keeps {
            assert_eq!((st.path.as_deref(), st.saved_revision), (Some("art.tif"), st.revision), "{mode}");
        } else {
            assert_eq!(identity(&app), before, "{mode}: the flat TIFF is a copy");
        }
    }
}
