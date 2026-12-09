//! Background model requests share the normal transport, retry and cost ledger.
use serde_json::Value;
use super::{ModelConfig, Runtime};

impl Runtime {
    pub(crate) async fn auxiliary_completion(
        &self, model: &ModelConfig, parent: &str, actor: &str, name: &str,
        messages: &[Value], tools: &[Value],
    ) -> Result<crate::chat::Completion, String> {
        let mut bill = self.begin_child_billing(parent, actor, name, &Value::Null, model).await;
        let completion = model.complete(messages, tools, |text| bill.observe_text(text)).await?;
        self.settle_child_billing(&bill, completion.usage.as_ref(), completion.responses_duration_ms).await?;
        Ok(completion)
    }
}
