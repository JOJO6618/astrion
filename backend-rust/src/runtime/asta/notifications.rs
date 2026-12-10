//! A single durable notification outbox for explicitly delivered Asta messages.
use rusqlite::params;
use serde_json::{Value,json};
use super::{Asta,state::Timeline};

impl Timeline {
    pub(super) fn clear_notifications(&self)->Result<(),String>{
        self.connect()?.execute("UPDATE notifications SET delivered=1,lease_token=NULL,lease_until=0 WHERE delivered=0",[]).map_err(|e|e.to_string())?;Ok(())
    }
    fn claim_notifications(&self,title:&str)->Result<Value,String>{
        let mut connection=self.connect()?;
        let transaction=connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e|e.to_string())?;
        let now=super::super::now();
        let rows={
            // Ignore automatic notifications left in the outbox by earlier versions.
            let mut statement=transaction.prepare("SELECT n.message_id,m.body FROM notifications n JOIN messages m ON m.id=n.message_id WHERE n.delivered=0 AND n.lease_until<=?1 AND json_extract(m.body,'$.notify')=1 ORDER BY m.seq LIMIT 10").map_err(|e|e.to_string())?;
            statement.query_map([now],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))).map_err(|e|e.to_string())?.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?
        };
        let mut notices=Vec::new();
        for (id,raw) in rows {
            let row:Value=serde_json::from_str(&raw).map_err(|e|e.to_string())?;
            let text=row["text"].as_str().or_else(||row["card"]["question"].as_str()).map(str::to_owned).unwrap_or_else(||{
                row["attachments"].as_array().into_iter().flatten().filter_map(|item|item["name"].as_str()).collect::<Vec<_>>().join(", ")
            });
            let token=uuid::Uuid::new_v4().to_string();
            transaction.execute("UPDATE notifications SET lease_token=?2,lease_until=?3 WHERE message_id=?1",params![id,token,now+60.0]).map_err(|e|e.to_string())?;
            notices.push(json!({"id":id,"token":token,"title":title,"body":text.chars().take(220).collect::<String>()}));
        }
        transaction.commit().map_err(|e|e.to_string())?;
        Ok(json!({"success":true,"enabled":true,"data":notices}))
    }
    fn ack_notification(&self,id:&str,token:&str,error:Option<&str>)->Result<Value,String>{
        let affected=if let Some(error)=error {
            self.connect()?.execute("UPDATE notifications SET lease_token=NULL,lease_until=?3,error=?4 WHERE message_id=?1 AND lease_token=?2 AND delivered=0",params![id,token,super::super::now()+300.0,error])
        }else{
            self.connect()?.execute("UPDATE notifications SET delivered=1,lease_token=NULL,lease_until=0,error=NULL WHERE message_id=?1 AND lease_token=?2 AND delivered=0",params![id,token])
        }.map_err(|e|e.to_string())?;
        Ok(json!({"success":true,"acknowledged":affected==1}))
    }
}
impl Asta {
    pub(super) fn claim_notifications(&self)->Result<Value,String>{
        let state=self.state()?;
        if !state.settings.enabled||!state.settings.notifications{self.0.timeline.clear_notifications()?;return Ok(json!({"success":true,"enabled":false,"data":[]}));}
        let preferences=self.preferences();
        self.0.timeline.claim_notifications(preferences["self_identify"].as_str().filter(|name|!name.trim().is_empty()).unwrap_or("Asta"))
    }
    pub(super) fn ack_notification(&self,id:&str,token:&str,error:Option<&str>)->Result<Value,String>{self.0.timeline.ack_notification(id,token,error)}
}

#[cfg(test)]
#[path = "../../../../test/2026-12-09_Asta/notifications.rs"]
mod tests;
