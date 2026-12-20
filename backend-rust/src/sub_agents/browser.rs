//! Shared Asta browser, invoked under the real child's fixed workspace scope.
use std::{path::Path,time::Duration};
use serde_json::{Value,json};
use base64::Engine;
use super::{SubAgents,Parent,scope::ChildScope};

impl SubAgents {
    pub(super) async fn browser_tool(&self,parent:&Parent,scope:&ChildScope,name:&str,arguments:&Value)->Result<Value,String>{
        scope.check()?;
        self.authorize_child_execution(parent,scope)?;
        let (bridge,identity,epoch)=self.runtime.assistant_browser_identity(&parent.conversation_id)?;
        let op=name.strip_prefix("browser_").ok_or("Invalid browser tool")?;
        let mut args=arguments.as_object().cloned().ok_or("Browser arguments must be an object")?;
        args.shift_remove("intent");
        let site=if op!="downloads"&&!(op=="tabs"&&args.get("action").is_some_and(|action|action!="select")){
            bridge.call_guarded(&json!({"call_id":uuid::Uuid::new_v4().simple().to_string(),"op":"site","identity":identity,"args":{"tab_id":args.get("tab_id")}}),Duration::from_secs(5)).await?
        }else{Value::Null};
        if !scope.can_write()&&crate::runtime::native_browser::action(op,&args,&site){return Err("Read-only child cannot perform browser actions".into());}
        scope.check()?;self.runtime.assistant_browser_identity(&parent.conversation_id)?;
        let mut files=Vec::new();
        if matches!(op,"navigate"|"tabs")&&let Some(url)=args.get("url").and_then(Value::as_str).filter(|url|url.to_ascii_lowercase().starts_with("file:")){
            let url=reqwest::Url::parse(url).map_err(|e|e.to_string())?;
            if !url.host_str().is_none_or(|host|host=="localhost"){return Err("Only local file URLs are supported".into());}
            let path=url.to_file_path().map_err(|_|"Invalid local file URL")?;
            self.runtime.check_host_data_path(scope.process_mode(), &path)?;
            self.runtime.assistant_child_file_root(&parent.workspace_id,&parent.root,&path,false)?;
            files.push(url.to_string());
        }
        if let Some(url)=site["url"].as_str().filter(|url|url.to_ascii_lowercase().starts_with("file:")){
            let url=reqwest::Url::parse(url).map_err(|e|e.to_string())?;
            let path=url.to_file_path().map_err(|_|"Invalid local file URL")?;
            self.runtime.check_host_data_path(scope.process_mode(), &path)?;
            self.runtime.assistant_child_file_root(&parent.workspace_id,&parent.root,&path,false)?;
            files.push(url.to_string());
        }
        let mut paths=Vec::new();
        if matches!(op,"drop"|"file_upload"){
            for path in args.get("paths").and_then(Value::as_array).into_iter().flatten(){
                let path=scope.file_path(&self.runtime,path)?;
                let root=self.runtime.assistant_child_file_root(&parent.workspace_id,&parent.root,Path::new(&path),false)?;
                crate::tools::read_file::ReadFile::open(&root,self.registry.data_dir()).map_err(|e|e.to_string())?.read_bytes(&path)?;
                paths.push(path);
            }
            args.insert("paths".into(),json!(paths));
        }
        let mut payload=json!({"call_id":uuid::Uuid::new_v4().simple().to_string(),"op":op,"identity":identity,"epoch":epoch,"args":args,
            "file_urls":files,"readable_paths":paths,"reveal":false});
        if scope.can_write(){
            payload["any_site"]=json!(true);
            self.runtime.check_host_data_path(scope.process_mode(), &parent.root.join(".astrion/browser_downloads"))?;
            let root=crate::knowledge::storage::open_canonical_dir(&parent.root).map_err(|e|e.to_string())?;
            let directory=crate::knowledge::storage::ensure_dir(&root,".astrion").and_then(|root|crate::knowledge::storage::ensure_dir(&root,"browser_downloads")).map_err(|e|e.to_string())?;
            drop(directory);
            payload["download_dir"]=json!(parent.root.join(".astrion/browser_downloads"));
        }else{payload["allowed_sites"]=json!([]);payload["allow_downloads"]=json!(false); }
        let mut result=bridge.call_guarded(&payload,Duration::from_secs(150)).await?;
        scope.check()?;self.runtime.assistant_browser_identity(&parent.conversation_id)?;
        if let Some(image)=result.as_object_mut().and_then(|result|result.shift_remove("image_base64")).and_then(|image|image.as_str().map(str::to_owned)){
            let bytes=base64::engine::general_purpose::STANDARD.decode(image).map_err(|_|"Invalid browser screenshot")?;
            image::load_from_memory(&bytes).map_err(|_|"Invalid browser screenshot")?;
            result["media_ref"]=crate::runtime::guidance::media::store_verified_media(self.registry.data_dir(),&bytes,"image/png","image",None)?;
        }
        Ok(result)
    }
}
