use super::*;
use crate::conversation_idle::{LAST_FINISHED_AT, input_start, is_notice};

fn send<'a>(parent_id: Option<&'a str>, message_id: &str) -> Selection<'a> {
    Selection::Send {
        parent_id,
        message: json!({"role":"user", "message_id":message_id, "content":message_id}),
    }
}

#[test]
fn chat_idle_threshold_preserves_branch_versions_and_model_order() {
    let isolated = Isolated::new();
    let paths = ChatPaths::new(&isolated.0);
    let first = begin(
        &paths,
        ID,
        "initial",
        send(None, "first"),
        Some(initial(&paths)),
        None,
        None,
        &Value::Null,
        NOW,
        true,
    )
    .unwrap();
    let first_turn = first["value"]["id"].as_str().unwrap();
    finish(&paths, ID, first_turn, "complete", NOW).unwrap();
    assert_eq!(
        paths.read_raw(ID).unwrap()["metadata"][LAST_FINISHED_AT],
        NOW
    );

    let start = |operation, selection, time, initiated| {
        begin(
            &paths,
            ID,
            operation,
            selection,
            None,
            None,
            None,
            &Value::Null,
            time,
            initiated,
        )
        .unwrap()
    };
    let early = start(
        "early",
        send(Some("first"), "early_user"),
        NOW + 3599.999,
        true,
    );
    let early_turn = early["value"]["id"].as_str().unwrap();
    let early_path = paths
        .read_document(ID)
        .unwrap()
        .chat_turn_path(early_turn)
        .unwrap();
    assert_eq!(early_path.len(), 2);
    // Recovery closes an interrupted stored turn without replacing the last observed finish.
    recover(&paths, ID, early_turn, "failed", NOW + 3599.999).unwrap();
    assert_eq!(
        paths.read_raw(ID).unwrap()["metadata"][LAST_FINISHED_AT],
        NOW
    );

    let exact = start(
        "exact",
        send(Some("first"), "exact_user"),
        NOW + 3600.0,
        true,
    );
    let exact_turn = exact["value"]["id"].as_str().unwrap();
    let document = paths.read_document(ID).unwrap();
    let path = document.chat_turn_path(exact_turn).unwrap();
    assert_eq!(path.len(), 3);
    assert!(is_notice(&path[1]));
    assert_eq!(input_start(&path, 2), 1);
    assert_eq!(path[2]["content"], "exact_user");
    let history = document.chat_turn_history(exact_turn).unwrap();
    assert_eq!(history[history.len() - 2]["content"], crate::message_origin::event("conversation_idle_notice", path[1]["content"].as_str().unwrap()));
    assert_eq!(history[history.len() - 1]["content"], "exact_user");
    assert_eq!(
        document.chat_siblings("exact_user").unwrap(),
        ["early_user", "exact_user"]
    );
    assert!(
        document
            .chat_path(Some("early_user"))
            .unwrap()
            .iter()
            .all(|m| !is_notice(m))
    );
    recover_with_partial(&paths, ID, exact_turn, "stopped", NOW + 3601.0, None, true).unwrap();
    assert_eq!(
        paths.read_raw(ID).unwrap()["metadata"][LAST_FINISHED_AT],
        NOW + 3601.0
    );

    let edit = start(
        "edit",
        Selection::EditAndSend {
            message_id: "exact_user",
            content: "edited",
        },
        NOW + 3602.0,
        true,
    );
    let edit_turn = edit["value"]["id"].as_str().unwrap();
    let edited_path = paths
        .read_document(ID)
        .unwrap()
        .chat_turn_path(edit_turn)
        .unwrap();
    assert_eq!(edited_path.len(), 2);
    assert_eq!(edited_path[1]["content"], "edited");
    finish(&paths, ID, edit_turn, "complete", NOW + 3603.0).unwrap();

    let regen = start(
        "regen",
        Selection::Regenerate {
            turn_id: exact_turn,
        },
        NOW + 7203.0,
        true,
    );
    let regen_turn = regen["value"]["id"].as_str().unwrap();
    assert_eq!(
        paths
            .read_document(ID)
            .unwrap()
            .chat_turn_path(regen_turn)
            .unwrap(),
        path
    );
    finish(&paths, ID, regen_turn, "complete", NOW + 7204.0).unwrap();

    let auto = start(
        "auto",
        send(Some("first"), "automatic_user"),
        NOW + 10804.0,
        false,
    );
    let auto_turn = auto["value"]["id"].as_str().unwrap();
    assert_eq!(
        paths
            .read_document(ID)
            .unwrap()
            .chat_turn_path(auto_turn)
            .unwrap()
            .len(),
        2
    );
    finish(&paths, ID, auto_turn, "complete", NOW + 10805.0).unwrap();
    let copy = crate::chat_mode::duplicate::duplicate(&paths, ID, &json!({"operation_id":"copy"}))
        .unwrap();
    let copy = paths.read_raw(&copy).unwrap();
    assert!(copy["metadata"][LAST_FINISHED_AT].is_null());
    assert!(copy["messages"].as_array().unwrap().iter().any(is_notice));
}
