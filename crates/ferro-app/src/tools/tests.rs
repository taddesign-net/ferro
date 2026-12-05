use super::*;
use ferro_core::model::{Document, ElementId};
use ferro_core::topo::FaceId;
use ferro_core::AnyCommand;

fn box_session() -> (ferro_core::Session, ElementId) {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
    let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
    let o = s.execute(cmd, &ExecContext::user()).unwrap();
    let id = serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap();
    (s, id)
}

#[test]
#[ignore = "starts Ferro Link and sets FERRO_HOME; run with --ignored --test-threads=1"]
fn ux_open_or_new_document_ends_the_running_tool() {
    use crate::ui::type_edit::EditState;
    let home = std::env::temp_dir().join(format!("ferro-ux-open-tool-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let ctx = eframe::egui::Context::default();
    let mut app = crate::app::FerroApp::with_context(&ctx, None);
    app.new_document();

    let (session, id) = box_session();
    let file = home.join("box.json");
    std::fs::write(&file, ferro_io::document_to_json(session.doc()).unwrap()).unwrap();

    let busy = |app: &mut crate::app::FerroApp| {
        app.set_tool(ToolKind::Move);
        app.interaction.set_editing(Some(EditState::Form(id)));
        app.interaction
            .sub_selection_mut()
            .push(SubPick::Face(FaceId(1)));
    };
    let idle = |app: &crate::app::FerroApp| {
        app.interaction.tool().kind == ToolKind::Select
            && app.interaction.editing().is_none()
            && app.interaction.sub_selection().is_empty()
    };

    busy(&mut app);
    app.open_path(file.clone());
    assert!(app.doc().contains(id), "the file opened");
    assert!(idle(&app), "File > Open ends the tool and edit mode");

    busy(&mut app);
    app.new_document();
    assert!(!app.doc().contains(id), "a new document");
    assert!(idle(&app), "File > New ends the tool and edit mode");

    let _ = std::fs::remove_dir_all(&home);
}
