//! Explicitly sent messages are the only assistant content in the visible timeline.
use std::collections::BTreeSet;
use serde_json::{Value,json};
use super::{Asta,Runtime};

pub(super) fn message_id(task:&str,call:&str)->String {
    format!("send-{}",crate::conversation_transfer::sha256(format!("{task}/{call}").as_bytes()))
}
impl Asta {
    pub(in crate::runtime) fn close_streams(&self,task:&str)->Result<(),String>{self.0.timeline.close_streams(Some(task))}

    fn publish(&self,task:&str,id:&str,body:Value)->Result<Value,String> {
        {let state=self.state()?;
            let notify=state.settings.enabled&&state.settings.notifications&&body["status"]=="sent"&&(body["type"]!="card"||body["card"]["type"]=="ask_user");
            self.0.timeline.put_with_notification(id,body,notify)?;
        }
        let message=self.0.timeline.get(id)?.ok_or("Message was not persisted")?;
        self.0.runtime.emit(task,"asta_message",message.clone())?;
        Ok(message)
    }
    pub(super) fn stream_text(&self,task:&str,call:&str,text:&str)->Result<(),String> {
        if text.is_empty(){return Ok(());}
        let id=message_id(task,call);
        if self.0.timeline.get(&id)?.is_some_and(|row|row["status"]=="sent"){return Ok(());}
        self.publish(task,&id,json!({"role":"assistant","type":"text","text":text,"status":"streaming","task_id":task}))?;
        Ok(())
    }
    pub(super) fn interrupt_messages(&self,task:&str,calls:&BTreeSet<String>)->Result<(),String> {
        for call in calls {
            let id=message_id(task,call);
            if let Some(mut row)=self.0.timeline.get(&id)? && row["status"]=="streaming" {
                row["status"]=json!("interrupted");
                self.0.timeline.put(&id,row)?;
            }
        }
        Ok(())
    }
    pub(super) fn send_message(&self,task:&str,call:&str,args:&Value)->Result<Value,String> {
        let id=message_id(task,call);
        if let Some(row)=self.0.timeline.get(&id)? && row["status"]=="sent" {
            return Ok(json!({"success":true,"message_id":id,"duplicate":true}));
        }
        let kind=args["type"].as_str().ok_or("Message type is required")?;
        let mut body=json!({"role":"assistant","type":kind,"status":"sent","task_id":task});
        match kind {
            "text"=>{
                let text=args["text"].as_str().filter(|s|!s.trim().is_empty()).ok_or("Text cannot be empty")?;
                if !args["attachments"].is_null()||!args["card"].is_null(){return Err("One message can contain only one type".into());}
                body["text"]=json!(text);
            }
            "image"|"video"|"file"=>{
                if !args["text"].is_null()||!args["card"].is_null(){return Err("One message can contain only one type".into());}
                let attachments=args["attachments"].as_array().filter(|items|!items.is_empty()).ok_or("Attachments are required")?;
                let mut files=Vec::new();
                for item in attachments {
                    let path=item["path"].as_str().ok_or("Attachment path is required")?;
                    let (root,path)=self.authorized_file(task,path,false)?;
                    let data=self.0.catalog.host_data_dir();
                    let bytes=self.file_reader(&root)?.read_bytes(&path)?;
                    let name=std::path::Path::new(&path).file_name().and_then(|s|s.to_str()).ok_or("Invalid file name")?;
                    if kind=="file" {
                        files.push(json!({"path":path,"name":name,"size":bytes.len(),"mime_type":mime_guess::from_path(&path).first_or_octet_stream().as_ref()}));
                    } else {
                        let mime=if kind=="image" {
                            image::guess_format(&bytes).map_err(|_|"The attachment is not a supported image")?.to_mime_type().to_owned()
                        } else {
                            if !(bytes.starts_with(b"\x1aE\xdf\xa3")||bytes.get(4..8)==Some(b"ftyp")||bytes.get(4..8)==Some(b"moov")) {
                                return Err("The attachment is not a supported video".into());
                            }
                            crate::legacy::media::legacy_mime(&path).filter(|(k,_)|*k=="video").ok_or("Unsupported video format")?.1.to_owned()
                        };
                        let reference=super::super::guidance::media::store_verified_media(data,&bytes,&mime,kind,Some(&path))?;
                        files.push(json!({"name":name,"path":path,"size":bytes.len(),"media_ref":reference}));
                    }
                }
                body["attachments"]=json!(files);
            }
            "card"=>{
                if !args["text"].is_null()||!args["attachments"].is_null(){return Err("One message can contain only one type".into());}
                let card=&args["card"];
                match card["type"].as_str() {
                    Some("ask_user")=>{
                        card["question"].as_str().filter(|s|!s.trim().is_empty()).ok_or("Card question is required")?;
                        let options=card["options"].as_array().filter(|rows|rows.len()>=2).ok_or("At least two options are required")?;
                        let mut unique=BTreeSet::new();
                        for option in options {let text=option.as_str().filter(|s|!s.trim().is_empty()).ok_or("Option cannot be empty")?;if !unique.insert(text){return Err("Options must be unique".into());}}
                    }
                    Some("schedule")=>{
                        let plan=self.schedule_service()?.detail(card["schedule_id"].as_str().ok_or("schedule_id is required")?).map_err(|e|e.to_string())?;
                        body["card"]=card.clone();body["card"]["revision"]=plan["definition"]["revision"].clone();
                    }
                    Some("conversation")=>{
                        let workspace=self.target_workspace(card["workspace_id"].as_str().ok_or("workspace_id is required")?)?;
                        let id=card["conversation_id"].as_str().ok_or("conversation_id is required")?;
                        let store=self.0.runtime.store().map_err(|e|e.message)?;
                        let document=store.read(&workspace.id,id).map_err(|e|e.message)?;
                        super::super::goals::verify_conversation_root(&workspace.path,document.raw()).map_err(|e|e.message)?;
                    }
                    Some("avatar")=>(),
                    Some("settings") if card["section"]=="personalization"=>(),
                    _=>return Err("Unsupported card".into()),
                }
                if body["card"].is_null(){body["card"]=card.clone();}
            }
            _=>return Err("Unsupported message type".into()),
        }
        self.publish(task,&id,body)?;
        {let mut state=self.state()?;state.welcomed=true;state.last_activity=super::super::now();self.persist(&state)?;}
        Ok(json!({"success":true,"message_id":id}))
    }
    pub fn answer_card(&self,id:&str,option:usize)->Result<Value,String> {
        let _cards=self.0.card_writes.lock().map_err(|e|e.to_string())?;
        self.require_no_reset()?;
        let row=self.0.timeline.get(id)?.filter(|row|row["status"]=="sent"&&row["card"]["type"]=="ask_user").ok_or("Question card is unavailable")?;
        if row["expired"]==true{return Err("Question card has expired".into());}
        let text=row["card"]["options"].get(option).and_then(Value::as_str).ok_or("Invalid option")?;
        let message_id=format!("answer-{}",crate::conversation_transfer::sha256(id.as_bytes()));
        if let Some(existing)=self.0.timeline.get(&message_id)? {
            let selected=row["card"]["options"].as_array().and_then(|options|options.iter().position(|option|*option==existing["text"])).ok_or("Stored card answer no longer matches")?;
            let mut row=row;row["answer"]=json!(selected);self.0.timeline.put(id,row)?;
            return Ok(json!({"success":true,"duplicate":true,"message":existing,"card_message":self.0.timeline.get(id)?}));
        }
        let mut result=self.accept_user(&json!({"message_id":message_id,"message":text,"card_id":id}))?;
        let mut row=row;row["answer"]=json!(option);self.0.timeline.put(id,row)?;
        result["card_message"]=self.0.timeline.get(id)?.ok_or("Answered card was not persisted")?;
        Ok(result)
    }
}

/// Dropped streams keep the already visible fragment and mark it interrupted.
/// Successful tool execution later calibrates that same row to the final text.
pub(in crate::runtime) struct SendStream { service:Option<Asta>,task:String,calls:BTreeSet<String>,success:bool }
impl SendStream {
    pub fn new(runtime:&Runtime,task:&str)->Self {Self {service:runtime.store().ok().and_then(|store|store.tasks.get(task).filter(|task|task.asta).map(|_|())).and_then(|_|runtime.asta_service()),task:task.into(),calls:BTreeSet::new(),success:false}}
    pub fn is_active(&self) -> bool { self.service.is_some() }
    pub fn push(&mut self,delta:&crate::chat::ToolCallDelta<'_>)->Result<(),String>{
        if delta.name!="send_message_to_user"||delta.id.is_empty(){return Ok(());}
        if super::stream::string_field(delta.arguments,"type").is_some_and(|(kind,closed)|closed&&kind=="text")
            && let Some((text,_))=super::stream::string_field(delta.arguments,"text")
            && let Some(service)=&self.service {
            service.stream_text(&self.task,delta.id,&text)?;
            self.calls.insert(delta.id.into());
        }
        Ok(())
    }
    pub fn ready(&mut self){self.success=true;}

}
impl Drop for SendStream {
    fn drop(&mut self){if !self.success && let Some(service)=&self.service {let _=service.interrupt_messages(&self.task,&self.calls);}}
}

pub(in crate::runtime) fn successful_send_batch(messages:&[Value])->bool {
        let mut sent=false;
        // Only the immediately preceding tool batch can acknowledge this reply.
        // A new user/guidance message, an unrelated batch or a failed send cannot.
        let Some(index)=messages.iter().rposition(|message|message["role"]!="tool")else{return false;};
        let Some(calls)=messages[index]["tool_calls"].as_array()else{return false;};
        for message in &messages[index+1..] {
            let result=message["content"].as_str().and_then(|text|serde_json::from_str::<Value>(text).ok());
            if result.as_ref().is_some_and(|result|result["success"]==false){return false;}
            // Model requests omit tool-result names; resolve the committed call ID.
            if calls.iter().any(|call|call["id"]==message["tool_call_id"]&&call["function"]["name"]=="send_message_to_user") {
                if !result.as_ref().is_some_and(|result|result["success"]==true){return false;}
                sent=true;
            }
        }
        sent
    }
