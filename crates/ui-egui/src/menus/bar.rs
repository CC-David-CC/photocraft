use craft::menu::{MenuBar, MenuBarUi, Node, Target};
use craft::ui::contract::Tracked;
use craft::ui::runtime::derived::derived;
use std::sync::Arc;

use super::PhotocraftApp;
use super::items;
use super::menu_gate;

/// Mnemonic letters of the top-level menus, followed by the English command-specific letters.
const PREFERRED: [(&str, char); 11] = [
    ("File", 'F'),
    ("Edit", 'E'),
    ("Image", 'I'),
    ("Layer", 'L'),
    ("Type", 'Y'),
    ("Select", 'S'),
    ("Filter", 'T'),
    ("View", 'V'),
    ("Window", 'W'),
    ("Help", 'H'),
    ("layer.new.layerFromBackground", 'B'),
];

fn mnemonic_letters(language: &str) -> &'static [(&'static str, char)] {
    // The measured English B of "Background" (#20023). Translated menus keep their own letters.
    if language == "en" { &PREFERRED } else { &PREFERRED[..super::TOP_MENUS.len()] }
}

/// Draws the in-window menu bar over the one menu model. Picks are fired commands from
/// `FireSource::Menu`, run by the frame's command drain; the bar's keys wait while a dialog or the
/// shortcut recorder has the keyboard.
pub fn menu_bar(app: &mut PhotocraftApp, ui: &mut egui::Ui) {
    let (gate, _) = menu_gate(app);
    let ctx = ui.ctx().clone();
    let model = items::model(app, &ctx);
    let narrow = narrow_web_bar(&ctx, &model.bar, items::target(&ctx), ctx.content_rect().width());
    let shown = narrow.as_deref().unwrap_or(&model.bar);
    let bar =
        MenuBarUi::new(shown).mnemonics(mnemonic_letters(crate::i18n::current().code())).help_search(true).keyboard(!(gate.modal || gate.recording_shortcut));
    if narrow.is_some() {
        bar.custom_content(&|key, ui| show_narrow_export(shown, key, ui)).show(ui);
    } else {
        bar.show(ui);
    }
}

const NARROW_EXPORT: &str = "photocraft-narrow-export";

fn narrow_export_row(node: &Node) -> bool {
    matches!(node, Node::Item(item) if matches!(item.command.id.as_str(), "file.export.exportAs" | "file.export.saveForWebLegacy"))
}

fn narrow_export_rows<'a>(bar: &'a MenuBar, key: &str) -> Option<&'a [Node]> {
    bar.menu(craft::menu::MenuRole::File)?.children.iter().find_map(|node| match node {
        Node::Submenu { children, custom: Some(id), .. } if id == key => Some(children.as_slice()),
        _ => None,
    })
}

// A command row resolves its runtime shortcut even if its model chord is
// absent. Suppress the painted hint explicitly on these two rows only.
fn show_narrow_export(bar: &MenuBar, key: &str, ui: &mut egui::Ui) {
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::menu::MenuItem;
    let Some(nodes) = narrow_export_rows(bar, key) else { return };
    for node in nodes {
        if let Node::Item(item) = node
            && narrow_export_row(node)
        {
            let mut row = MenuItem::command(item.command.clone()).label(item.label.clone()).enabled(item.enabled).id_salt(item.command.key()).hide_shortcut();
            if let Some(tint) = item.tint {
                row = row.tint(tint);
            }
            if let Some(key) = &item.key {
                row = row.automation_key(key.as_str());
            }
            row.show(ui);
        } else {
            craft::menu::context::rows(ui, std::slice::from_ref(node));
        }
    }
}

/// On a phone the flyout can have only 100 points alongside the first menu.
/// Keep the two flip directions distinct and free the shortcut column for
/// export labels. Only the in-window presentation changes, never the keymap.
fn narrow_web_bar(ctx: &egui::Context, bar: &Tracked<MenuBar>, target: Target, width: f32) -> Option<Arc<Tracked<MenuBar>>> {
    if target != Target::Web || width >= 540.0 {
        return None;
    }
    fn shorten(nodes: &mut [Node]) {
        for node in nodes {
            match node {
                Node::Submenu { children, .. } => shorten(children),
                Node::Item(item) => {
                    let short = match item.command.id.as_str() {
                        "image.imageRotation.flipCanvasHorizontal" if item.label == "Flip Canvas Horizontal" => tl!("Flip Horiz."),
                        "image.imageRotation.flipCanvasVertical" if item.label == "Flip Canvas Vertical" => tl!("Flip Vert."),
                        "file.export.exportAs" | "file.export.saveForWebLegacy" => {
                            item.shortcut = None;
                            continue;
                        }
                        _ => continue,
                    };
                    item.tooltip.get_or_insert_with(|| item.label.clone());
                    item.label = short.to_string();
                }
                _ => {}
            }
        }
    }
    Some(derived(ctx, egui::Id::unique("photocraft-narrow-web-menu"), bar, || {
        let mut shown = (**bar).clone();
        for menu in &mut shown.menus {
            shorten(&mut menu.children);
            if menu.role == craft::menu::MenuRole::File {
                for node in &mut menu.children {
                    if let Node::Submenu { children, custom, .. } = node
                        && children.iter().any(narrow_export_row)
                        && children.iter().any(|row| matches!(row, Node::Item(item) if item.enabled))
                    {
                        *custom = Some(NARROW_EXPORT.into());
                    }
                }
            }
        }
        Tracked::new(shown)
    }))
}

/// The commands of the menu model's bar as the command palette lists them, with each path and the English names the model carries. The model's
/// source is laid out with the options the model was built with, so the palette and the bars agree.
pub(crate) fn help_entries(app: &mut PhotocraftApp, ctx: &egui::Context) -> Vec<craft::ui::menu::HelpEntry> {
    use craft::menu::LayoutOptions;
    let lang = crate::i18n::current();
    let model = items::model(app, ctx);
    let label = |s: &'static str| crate::i18n::tr(lang, s).to_string();
    let keys = |chord: &craft::keymap::Chord| craft::ui::runtime::commands::holder(ctx, chord);
    let options = LayoutOptions::new(crate::native_menu::APP_NAME).label(&label).keys(&keys);
    model.source().help_entries(items::target(ctx), &options)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "layer_from_background_access_key_tests.rs"]
mod layer_from_background_access_key_tests;

#[test]
fn narrow_web_menu_distinguishes_canvas_directions_and_keeps_desktop_shortcuts() {
    use craft::keymap::CommandRef;
    let _english = crate::i18n::language_scope(crate::i18n::Lang::from_code("en").unwrap());
    let mut app = PhotocraftApp::new(photocraft_engine::Session::new(), Default::default());
    app.run("file.new", serde_json::json!({"width": 64, "height": 48})).unwrap();
    // A live menu reads the active keymap. The frame installs that map.
    let mut h = crate::shortcut_dispatch::tests::app_harness(app);
    let ctx = h.ctx.clone();
    let full = &items::model(h.state_mut(), &ctx).bar;
    let phone = narrow_web_bar(&ctx, full, Target::Web, 390.0).unwrap();
    let horizontal = CommandRef::new("image.imageRotation.flipCanvasHorizontal");
    let vertical = CommandRef::new("image.imageRotation.flipCanvasVertical");
    let export = CommandRef::new("file.export.exportAs");
    assert_eq!(phone.find(&horizontal).unwrap().label, "Flip Horiz.");
    assert_eq!(phone.find(&vertical).unwrap().label, "Flip Vert.");
    assert_eq!(phone.find(&horizontal).unwrap().tooltip.as_deref(), Some("Flip Canvas Horizontal"));
    assert_eq!(phone.find(&export).unwrap().label, "Export As…");
    assert!(phone.find(&export).unwrap().shortcut.is_none());
    let rows = narrow_export_rows(&phone, NARROW_EXPORT).unwrap();
    assert_eq!(rows.iter().filter(|node| narrow_export_row(node)).count(), 2);
    assert!(narrow_export_rows(full, NARROW_EXPORT).is_none());
    let quick = CommandRef::new("file.export.quickExportAsPng");
    assert_eq!(phone.find(&quick), full.find(&quick));
    assert!(narrow_web_bar(&ctx, full, Target::Web, 1366.0).is_none());
    assert!(narrow_web_bar(&ctx, full, Target::Linux, 390.0).is_none());
    assert_eq!(full.find(&horizontal).unwrap().label, "Flip Canvas Horizontal");
    assert_eq!(full.find(&vertical).unwrap().label, "Flip Canvas Vertical");
    let chord = craft::ui::runtime::commands::chord(&ctx, &crate::shortcut_dispatch::keymap_command("file.export.exportAs"));
    assert!(chord.is_some());
    assert_eq!(full.find(&export).unwrap().shortcut, chord);
}
