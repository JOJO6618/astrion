//! Asta freezes its own prompt at creation and rebuilds it only at compaction.
use std::{collections::BTreeMap,path::Path};
use serde_json::{Map,Value};
use super::{Asta,ModelConfig,RuntimeError};

pub(in crate::runtime) fn build(service:&Asta,metadata:&mut Map<String,Value>,model:&ModelConfig,created:&str,context:&mut Vec<String>)->Result<String,RuntimeError> {
    use crate::message_origin::{block,RULES};
    let config = super::personalization::read_config(service.0.catalog.host_data_dir()).unwrap_or_default();
    let preferences = service.resolve_preferences(&config).map_err(RuntimeError::storage)?;
    let root=service.workspace().map_err(RuntimeError::storage)?.path;
    let workspaces=(service.0.workspaces)().map_err(RuntimeError::storage)?;
    let registered=workspaces.workspaces.iter().map(|workspace|format!("- {} | {} | {}",workspace.id,workspace.label,workspace.path.display())).collect::<Vec<_>>().join("\n");
    let memory_path=service.0.root.join("memory/MEMORY.md");
    let memory=match std::fs::read_to_string(&memory_path) {
        Ok(text)=>text,Err(error) if error.kind()==std::io::ErrorKind::NotFound=>String::new(),Err(error)=>return Err(RuntimeError::storage(error)),
    };
    let knowledge=crate::knowledge::Knowledge::open(&root,service.0.catalog.host_data_dir()).map_err(RuntimeError::storage)?;
    let skills=knowledge.skill_list_lines().map_err(RuntimeError::storage)?.join("\n");
    let time=super::super::system_prompt::start_time(created);
    let fields=BTreeMap::from([
        ("model_description",model.prompt_description.clone()),
        ("media_capabilities",match model.prompt_multimodal {
            "image,gpt_video" => "支持图片。视频附件通过 read_mediafile 按需读取画面和原声。",
            "image,video"=>"支持图片和视频。","image"=>"支持图片。","video"=>"支持视频。",_=>"仅支持文字。"
        }.into()),
        ("network_section","共享内置浏览器常开；联网工具按当前工具菜单提供。权限为 unrestricted，命令仍在 sandbox 中运行；沙箱外执行沿用单次审批。".into()),
        ("tool_catalog",super::tools::definitions().iter().filter_map(|row|row["function"]["name"].as_str()).collect::<Vec<_>>().join("、")),
        ("runtime_environment",format!("{} / {}，Astrion Host",std::env::consts::OS,std::env::consts::ARCH)),
        ("conversation_start_time",time),("timezone",jiff::Zoned::now().time_zone().iana_name().unwrap_or("system local").into()),
        ("default_workspace_path",root.display().to_string()),("registered_workspaces",registered),
        ("compression_archive_dir",service.0.root.join("archives").display().to_string()),
        ("dream_report_dir",service.0.catalog.host_data_dir().join("dream/batches").display().to_string()),
        ("chat_memory_path",service.0.catalog.host_data_dir().join("chat/memory/memories.json").display().to_string()),
        ("asta_memory_path",memory_path.display().to_string()),("asta_memory_content",memory),
    ]);
    let expand=|template:&str| {
        // One pass: text from a memory file cannot introduce another template slot.
        let mut rendered=String::new();let mut rest=template;
        while let Some((prefix,after))=rest.split_once('{') {
            rendered.push_str(prefix);
            let Some((key,tail))=after.split_once('}') else {rendered.push('{');rest=after;break;};
            if let Some(value)=fields.get(key){rendered.push_str(value);}else{rendered.push('{');rendered.push_str(key);rendered.push('}');}
            rest=tail;
        }
        rendered.push_str(rest);rendered
    };
    let mut parts=vec![include_str!("../../../../prompts/asta/static.txt").trim().to_owned()];
    parts.push(preferences.render());
    parts.push(expand(include_str!("../../../../prompts/asta/dynamic/capabilities.txt")));
    parts.push(RULES.trim().to_owned());
    context.push(block("workspace_info", &expand(include_str!("../../../../prompts/asta/dynamic/environment.txt"))));
    context.push(block("workspace_memory", &expand(include_str!("../../../../prompts/asta/dynamic/memory.txt"))));
    if !skills.is_empty(){context.push(block("available_skills", &skills));}
    if let Some(custom)=metadata.get("custom_system_prompt").and_then(Value::as_str).filter(|s|!s.is_empty()) {parts.push(custom.into());}
    let snapshot=serde_json::to_value(preferences).map_err(RuntimeError::storage)?;
    metadata.insert(super::personalization::FROZEN.into(),snapshot.clone());
    metadata.insert(super::personalization::BASELINE.into(),snapshot);
    Ok(parts.join("\n\n"))
}

impl Asta {
    pub(super) fn memory_path(&self)->std::path::PathBuf{self.0.root.join("memory/MEMORY.md")}
    pub(super) fn update_memory(&self,args:&Value)->Result<Value,String>{
        let _writes=self.0.memory_writes.lock().map_err(|e|e.to_string())?;
        let path=self.memory_path();
        let text=match std::fs::read_to_string(&path){Ok(text)=>text,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>String::new(),Err(e)=>return Err(e.to_string())};
        let original=crate::conversation_transfer::sha256(text.as_bytes());
        // Preserve non-numbered Markdown and continuation lines when commands edit the file.
        let mut preamble=Vec::new();let mut entries=Vec::<Vec<String>>::new();
        for line in text.lines(){
            let numbered=line.trim_start().split_once('.').filter(|(n,_)|!n.is_empty()&&n.bytes().all(|b|b.is_ascii_digit()));
            if let Some((_,body))=numbered{entries.push(vec![body.trim_start().into()]);}
            else if let Some(entry)=entries.last_mut(){entry.push(line.into());}else{preamble.push(line.to_owned());}
        }
        let index=args["index"].as_u64().and_then(|i|usize::try_from(i).ok()).filter(|i|*i>0);
        let content=||args["content"].as_str().filter(|s|!s.trim().is_empty()).map(str::to_owned).ok_or("content is required".to_owned());
        match args["operation"].as_str(){
            Some("append")=>entries.push(vec![content()?]),
            Some("replace")=>{let i=index.filter(|i|*i<=entries.len()).ok_or("Memory index is out of range")?;entries[i-1]=vec![content()?];}
            Some("delete")=>{let i=index.filter(|i|*i<=entries.len()).ok_or("Memory index is out of range")?;entries.remove(i-1);}
            _=>return Err("Unknown memory operation".into()),
        }
        let mut updated=preamble.join("\n");
        if !updated.is_empty(){updated.push('\n');}
        for (index,entry) in entries.iter().enumerate(){updated.push_str(&format!("{}. {}\n",index+1,entry.join("\n").trim_end()));}
        let latest=std::fs::read_to_string(&path).unwrap_or_default();
        if crate::conversation_transfer::sha256(latest.as_bytes())!=original{return Err("MEMORY.md changed during this operation; read it and retry".into());}
        crate::dream::state::save_text(Path::new(&path),&updated)?;
        Ok(serde_json::json!({"success":true,"path":path,"count":entries.len()}))
    }
}
