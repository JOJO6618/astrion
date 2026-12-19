//! Account-owned assistant configuration and the independently ordered visible timeline.
use std::{collections::BTreeSet, path::{Path, PathBuf}, sync::Arc};
use crate::sqlite_cache::{ConnectionCache, Lease};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(in crate::runtime) const DEFAULT_NAME: &str = "Asta";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Settings {
    pub enabled: bool,
    #[serde(default)]
    pub name: String,
    pub model: String,
    pub notifications: bool,
    pub free_pokes: bool,
    pub idle_compression_tokens: u64,
    pub hard_compression_tokens: u64,
    pub appearance: Appearance,
    pub sub_agent_model_low: String,
    pub sub_agent_model_medium: String,
    pub sub_agent_model_high: String,
    // Material names changed once: the old "plush" weave is now "fabric".
    pub schema: u32,
}
impl Default for Settings {
    fn default() -> Self { Self { enabled:false,name:DEFAULT_NAME.into(),model:String::new(),notifications:true,free_pokes:false,
        idle_compression_tokens:150_000,hard_compression_tokens:400_000,appearance:Appearance::default(),
        sub_agent_model_low:String::new(),sub_agent_model_medium:String::new(),sub_agent_model_high:String::new(),schema:1 } }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Appearance { pub material:String,pub palette:String,pub blush:bool,pub seams:bool }
impl Default for Appearance {
    fn default() -> Self { Self { material:"gloss".into(),palette:"apricot".into(),blush:true,seams:true } }
}
impl Settings {
    /// One-time rename. Stored "plush" used to be the woven cloth look, which is now called
    /// "fabric"; the new "plush" is a different, furrier material. Runs before the first save.
    pub fn migrate(&mut self) {
        if self.schema < 1 {
            if self.appearance.material == "plush" { self.appearance.material = "fabric".into(); }
            self.schema = 1;
        }
    }
    pub fn set_name(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.chars().count() > 120 {
            return Err("Asta name must be at most 120 characters".into());
        }
        self.name = if name.is_empty() { DEFAULT_NAME } else { name }.into();
        Ok(())
    }
    pub(super) fn child_model_key(&self, level: &str) -> Result<&str, String> {
        let (key, label) = match level {
            "low" => (&self.sub_agent_model_low, "低"),
            "medium" => (&self.sub_agent_model_medium, "中"),
            "high" => (&self.sub_agent_model_high, "高"),
            _ => return Err("intelligence 必须选择 same、high、medium 或 low。".into()),
        };
        if key.trim().is_empty() {
            return Err(format!("Asta 的{label}档子智能体模型未配置，请在 Asta 设置中选择模型。"));
        }
        Ok(key)
    }
    pub fn validate(&self) -> Result<(),String> {
        if self.idle_compression_tokens == 0 || self.hard_compression_tokens < self.idle_compression_tokens {
            return Err("Compression limits must be positive and hard limit must be at least the idle limit".into());
        }
        if !["fabric","plush","clay","gloss"].contains(&self.appearance.material.as_str())
            || !["apricot","cream","lilac","mint","sky","ink"].contains(&self.appearance.palette.as_str()) {
            return Err("Unknown Asta appearance".into());
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct State {
    pub settings:Settings,
    pub conversation_id:String,
    pub workspace_id:String,
    pub created_at:f64,
    pub last_activity:f64,
    pub welcomed:bool,
    pub consumed:BTreeSet<String>,
    pub canceled:BTreeSet<String>,
    pub delegated_tasks:Vec<String>,
    pub error:Option<String>,
    pub compression_index:u64,
    pub last_compression_night:Option<String>,
    pub archive_sequence:i64,
    pub default_root:Option<PathBuf>,
    pub context_reset_at:f64,
    pub full_reset_at:f64,
}
impl Default for State {
    fn default() -> Self { let now=super::super::now(); Self { settings:Settings::default(),
        conversation_id:format!("conv_asta_{}",uuid::Uuid::new_v4().simple()),workspace_id:"asta".into(),
        created_at:now,last_activity:now,welcomed:false,consumed:BTreeSet::new(),canceled:BTreeSet::new(),delegated_tasks:vec![],error:None,
        compression_index:0,last_compression_night:None,archive_sequence:0,default_root:None,context_reset_at:0.0,full_reset_at:0.0 } }
}
pub(super) fn load<T:serde::de::DeserializeOwned>(path:&Path)->Result<T,String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
}
pub(super) fn save<T:Serialize>(path:&Path,value:&T)->Result<(),String> {
    crate::dream::state::save(path,value)
}

#[derive(Clone)]
pub(super) struct Timeline {
    path: PathBuf,
    connections: Arc<ConnectionCache<()>>,
}
impl Timeline {
    pub fn open(root:&Path)->Result<Self,String> {
        std::fs::create_dir_all(root).map_err(|e|e.to_string())?;
        let timeline=Self { path:root.join("messages.sqlite3"), connections: Arc::default() };
        timeline.connect()?.execute_batch("CREATE TABLE IF NOT EXISTS messages(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT UNIQUE NOT NULL,created_at REAL NOT NULL,body TEXT NOT NULL);CREATE INDEX IF NOT EXISTS messages_time ON messages(created_at,seq);CREATE TABLE IF NOT EXISTS notifications(message_id TEXT PRIMARY KEY,delivered INTEGER NOT NULL DEFAULT 0,lease_token TEXT,lease_until REAL NOT NULL DEFAULT 0,error TEXT);").map_err(|e|e.to_string())?;
        let connection=timeline.connect()?;
        let columns=connection.prepare("PRAGMA table_info(messages)").map_err(|e|e.to_string())?
            .query_map([],|row|row.get::<_,String>(1)).map_err(|e|e.to_string())?
            .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        if !columns.iter().any(|name|name=="revision"){connection.execute_batch("ALTER TABLE messages ADD COLUMN revision INTEGER NOT NULL DEFAULT 0").map_err(|e|e.to_string())?;}
        connection.execute_batch("CREATE TABLE IF NOT EXISTS clock(id INTEGER PRIMARY KEY CHECK(id=1),revision INTEGER NOT NULL);INSERT OR IGNORE INTO clock VALUES(1,0);CREATE INDEX IF NOT EXISTS messages_revision ON messages(revision);").map_err(|e|e.to_string())?;
        Ok(timeline)
    }
    pub(super) fn connect(&self) -> Result<Lease<()>, String> {
        self.connections.checkout((), || {
            let db = Connection::open(&self.path).map_err(|e| e.to_string())?;
            db.busy_timeout(std::time::Duration::from_secs(15)).map_err(|e| e.to_string())?;
            db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;").map_err(|e| e.to_string())?;
            Ok(db)
        })
    }
    pub fn get(&self,id:&str)->Result<Option<Value>,String> {
        let raw:Option<(i64,String)>=self.connect()?.query_row("SELECT seq,body FROM messages WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|e.to_string())?;
        raw.map(|(sequence,raw)|{let mut body:Value=serde_json::from_str(&raw).map_err(|e|e.to_string())?;body["sequence"]=json!(sequence);Ok(body)}).transpose()
    }
    pub fn put(&self,id:&str,body:Value)->Result<(),String>{self.put_with_notification(id,body,false)}
    pub(super) fn put_with_notification(&self,id:&str,mut body:Value,notify:bool)->Result<(),String> {
        let mut connection=self.connect()?;
        let connection=connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e|e.to_string())?;
        body["id"]=json!(id);
        if notify {body["notify"]=json!(true);}
        let now=super::super::now();
        let existing:Option<f64>=connection.query_row("SELECT created_at FROM messages WHERE id=?1",[id],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
        body["created_at"]=json!(existing.unwrap_or_else(||body["created_at"].as_f64().unwrap_or(now)));
        connection.execute("UPDATE clock SET revision=revision+1 WHERE id=1",[]).map_err(|e|e.to_string())?;
        connection.execute("INSERT INTO messages(id,created_at,body,revision) VALUES(?1,?2,?3,(SELECT revision FROM clock WHERE id=1)) ON CONFLICT(id) DO UPDATE SET body=excluded.body,revision=excluded.revision",params![id,body["created_at"].as_f64().unwrap_or(now),body.to_string()]).map_err(|e|e.to_string())?;
        if notify{connection.execute("INSERT OR IGNORE INTO notifications(message_id) VALUES(?1)",[id]).map_err(|e|e.to_string())?;}
        connection.commit().map_err(|e|e.to_string())
    }

    pub(super) fn mark_context_reset(&self, id: &str, at: f64) -> Result<(), String> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)", [id], |row| row.get(0)).map_err(|e| e.to_string())?;
        if exists { return Ok(()); }
        tx.execute("UPDATE clock SET revision=revision+1 WHERE id=1", []).map_err(|e| e.to_string())?;
        tx.execute("UPDATE messages SET body=json_set(body,'$.expired',json('true')),revision=(SELECT revision FROM clock WHERE id=1) WHERE json_extract(body,'$.card.type')='ask_user' AND json_extract(body,'$.answer') IS NULL AND json_extract(body,'$.expired') IS NULL", []).map_err(|e| e.to_string())?;
        let marker = json!({"id":id,"role":"system","type":"context_reset","status":"sent","created_at":at});
        tx.execute("INSERT INTO messages(id,created_at,body,revision) VALUES(?1,?2,?3,(SELECT revision FROM clock WHERE id=1))", params![id,at,marker.to_string()]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub(super) fn reset(&self) -> Result<(), String> {
        self.connect()?.execute_batch("BEGIN IMMEDIATE; DELETE FROM notifications; DELETE FROM messages; UPDATE clock SET revision=revision+1 WHERE id=1; COMMIT;").map_err(|e| e.to_string())
    }

    pub fn page(&self,before:Option<i64>,limit:usize)->Result<Value,String> {
        let connection=self.connect()?;
        let connection=connection.unchecked_transaction().map_err(|e|e.to_string())?;
        let revision:i64=connection.query_row("SELECT revision FROM clock WHERE id=1",[],|r|r.get(0)).map_err(|e|e.to_string())?;
        let mut statement=connection.prepare("SELECT seq,body FROM messages WHERE (?1 IS NULL OR seq<?1) ORDER BY seq DESC LIMIT ?2").map_err(|e|e.to_string())?;
        let mut rows=statement.query_map(params![before,limit.clamp(1,200) as i64],|row| Ok((row.get::<_,i64>(0)?,row.get::<_,String>(1)?))).map_err(|e|e.to_string())?
            .map(|row| {let(seq,body)=row.map_err(|e|e.to_string())?;let mut body:Value=serde_json::from_str(&body).map_err(|e|e.to_string())?;body["sequence"]=json!(seq);Ok(body)}).collect::<Result<Vec<Value>,String>>()?;
        rows.reverse();
        let cursor=rows.first().and_then(|r|r["sequence"].as_i64());
        let more=cursor.is_some_and(|cursor| connection.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE seq<?1)",[cursor],|r|r.get::<_,bool>(0)).unwrap_or(false));
        Ok(json!({"messages":rows,"before":cursor,"has_more":more,"revision":revision}))
    }
    pub fn archive(&self,after:i64,through:i64)->Result<Vec<Value>,String> {
        let connection=self.connect()?;
        let mut statement=connection.prepare("SELECT body FROM messages WHERE seq>?1 AND seq<=?2 ORDER BY seq").map_err(|e|e.to_string())?;
        statement.query_map(params![after,through],|r|r.get::<_,String>(0)).map_err(|e|e.to_string())?
            .map(|raw|serde_json::from_str(&raw.map_err(|e|e.to_string())?).map_err(|e|e.to_string())).collect()
    }
    pub fn changes(&self,after:i64)->Result<Value,String> {
        let connection=self.connect()?;
        let connection=connection.unchecked_transaction().map_err(|e|e.to_string())?;
        let revision:i64=connection.query_row("SELECT revision FROM clock WHERE id=1",[],|r|r.get(0)).map_err(|e|e.to_string())?;
        let mut statement=connection.prepare("SELECT seq,body FROM messages WHERE revision>?1 ORDER BY seq").map_err(|e|e.to_string())?;
        let rows=statement.query_map([after],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).map_err(|e|e.to_string())?
            .map(|row|{let(seq,raw)=row.map_err(|e|e.to_string())?;let mut body:Value=serde_json::from_str(&raw).map_err(|e|e.to_string())?;body["sequence"]=json!(seq);Ok(body)}).collect::<Result<Vec<Value>,String>>()?;
        Ok(json!({"success":true,"messages":rows,"revision":revision}))
    }
    pub fn close_streams(&self,task:Option<&str>)->Result<(),String>{
        let connection=self.connect()?;
        let mut statement=connection.prepare("SELECT id,body FROM messages WHERE json_extract(body,'$.status')='streaming'").map_err(|e|e.to_string())?;
        let rows=statement.query_map([],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))).map_err(|e|e.to_string())?.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        drop(statement);
        drop(connection);
        for (id,raw) in rows {let mut row:Value=serde_json::from_str(&raw).map_err(|e|e.to_string())?;if task.is_none_or(|task|row["task_id"]==task){row["status"]=json!("interrupted");self.put(&id,row)?;}}
        Ok(())
    }
    pub fn revision(&self)->Result<i64,String> {
        self.connect()?.query_row("SELECT revision FROM clock WHERE id=1",[],|r|r.get(0)).map_err(|e|e.to_string())
    }
    pub fn last_sequence(&self)->Result<i64,String> {
        self.connect()?.query_row("SELECT COALESCE(MAX(seq),0) FROM messages",[],|r|r.get(0)).map_err(|e|e.to_string())
    }
}
