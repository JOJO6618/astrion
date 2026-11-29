use super::*;
use crate::conversation_idle::{LAST_FINISHED_AT, is_notice};

#[tokio::test]
async fn chat_idle_notice_stays_with_input_when_compressing_the_selected_branch() {
    let data = DataDir::new();
    let mut raw = data.write_fixture();
    raw["metadata"][LAST_FINISHED_AT] = json!(super::super::tasks::now() - 3601.0);
    raw["metadata"]["compress_limit_tokens"] = json!(4500);
    raw["messages"][0]["content"] = json!("Earlier context. ".repeat(200));
    data.save(&raw);

    let (model, mock) = MockModel::start(2, None);
    let server = mock.serve();
    let mode = mode(&data, model);
    let accepted = send(
        &mode,
        CONVERSATION,
        "resume",
        "resume after idle",
        Some("msg_answer_1"),
    );
    let result = wait_task(&mode, accepted["task_id"].as_str().unwrap()).await;
    assert_eq!(result["data"]["status"], "succeeded", "{result}");
    server.join().unwrap();

    let raw = data.raw(CONVERSATION);
    assert_eq!(
        raw["metadata"]["chat"]["summaries"][0]["message_ids"],
        json!(["msg_user_1", "msg_answer_1"])
    );
    let messages = raw["messages"].as_array().unwrap();
    let index = messages.iter().position(is_notice).unwrap();
    assert_eq!(messages[index + 1]["content"], "resume after idle");
}
