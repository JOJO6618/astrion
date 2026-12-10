//! Cross-workspace history reads retain the original source identity.
use serde_json::{Value,json};
use crate::conversation_db::Database;
use super::Asta;

impl Asta {
    fn history_database(&self,args:&Value)->Result<Option<(Database,String)>,String>{
        let data=self.0.catalog.host_data_dir();
        let (directory,source)=if args["scope"]=="chat" {(data.join("chat/conversations"),"chat".to_owned())}else{
            let workspace=self.target_workspace(args["workspace_id"].as_str().ok_or("workspace_id is required")?)?;
            (data.join("conversations").join(&workspace.id),workspace.id)
        };
        if !directory.join(crate::conversation_db::FILENAME).exists(){return Ok(None);}
        Ok(Some((Database::open_read_only(&directory)?,source)))
    }
    pub(super) fn search_history(&self,args:&Value)->Result<Value,String>{
        let Some((database,source))=self.history_database(args)? else{return Ok(json!({"success":true,"results":[],"count":0}));};
        let mut keywords=args["keywords"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(args["query"].as_str())
            .filter(|word|!word.trim().is_empty()).take(3).map(str::to_lowercase).collect::<Vec<_>>();keywords.dedup();
        for field in ["start_date","end_date"]{if let Some(date)=args[field].as_str(){date.parse::<jiff::civil::Date>().map_err(|_|format!("Invalid {field}"))?;}}
        if args["start_date"].as_str().zip(args["end_date"].as_str()).is_some_and(|(a,b)|a>b){return Err("start_date cannot be later than end_date".into());}
        let mut rows=database.rows()?;
        rows.sort_by(|a,b|b["updated_at"].as_str().cmp(&a["updated_at"].as_str()).then_with(||a["id"].as_str().cmp(&b["id"].as_str())));
        let limit=args["limit"].as_u64().unwrap_or(10).clamp(1,100) as usize;
        let mut results=Vec::new();
        for row in rows {
            let Some(id)=row["id"].as_str() else{continue;};
            let created=row["created_at"].as_str().and_then(|date|date.get(..10)).unwrap_or_default();
            if args["start_date"].as_str().is_some_and(|start|created<start)||args["end_date"].as_str().is_some_and(|end|created>end){continue;}
            let first=database.first_user(id)?.map(|user|content(&user["content"])).unwrap_or_default();
            let title=row["title"].as_str().unwrap_or_default();
            let haystack=format!("{title}\n{first}").to_lowercase();
            if !keywords.is_empty()&&!keywords.iter().any(|keyword|haystack.contains(keyword)){continue;}
            results.push(json!({"id":id,"title":title,"workspace_id":source,"first_user_message":first.chars().take(100).collect::<String>(),
                "created_at":row["created_at"],"updated_at":row["updated_at"],"total_messages":row["total_messages"]}));
            if results.len()>=limit{break;}
        }
        Ok(json!({"success":true,"results":results,"count":results.len(),"workspace_id":source}))
    }
    pub(super) fn review_history(&self,args:&Value)->Result<Value,String>{
        let Some((database,source))=self.history_database(args)? else{return Err("The history source is empty".into());};
        let id=args["conversation_id"].as_str().ok_or("conversation_id is required")?;
        let raw=database.read(id)?.ok_or("Conversation is unavailable in this source")?;
        let document=crate::legacy::LegacyDocument::from_value(raw).map_err(|e|e.message)?;
        let messages=if source=="chat"{json!(document.public_chat_path(None).map_err(|e|e.message)?)}else{document.raw()["messages"].clone()};
        let full=match args["content_mode"].as_str(){None|Some("dialogue")=>false,Some("full")=>true,_=>return Err("Invalid content_mode".into())};
        let text=super::super::conversation_review::lines::build(&messages,full,None).join("\n")+"\n";
        match args["mode"].as_str(){
            Some("read")=>Ok(json!({"success":true,"workspace_id":source,"conversation_id":id,"title":document.raw()["title"],"content":text})),
            Some("save")=>{
                if !id.strip_prefix("conv_").is_some_and(super::super::store::valid_component){return Err("Invalid conversation identity".into());}
                let directory=self.0.root.join("archives/history").join(&source);
                let path=directory.join(format!("{id}.md"));
                crate::dream::state::save_text(&path,&format!("# {}\n\n来源：{source}/{id}\n\n{text}",document.raw()["title"].as_str().unwrap_or(id)))?;
                Ok(json!({"success":true,"path":path,"characters":text.chars().count(),"workspace_id":source,"conversation_id":id}))
            }
            _=>Err("mode must be read or save".into()),
        }
    }
}
fn content(value:&Value)->String{
    value.as_str().map(str::to_owned).unwrap_or_else(||value.as_array().into_iter().flatten().filter_map(|part|part["text"].as_str()).collect::<Vec<_>>().join("\n"))
}
