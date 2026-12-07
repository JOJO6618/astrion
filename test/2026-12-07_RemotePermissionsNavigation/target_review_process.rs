use super::*;
use astrion_remote_device::{ExecutionPolicy, edit_authorization::{EditAuthorization, FileVersion, VALID_SECONDS}, session::Environment};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{fs, time::{SystemTime, UNIX_EPOCH}};

struct Target {
    base: PathBuf, root: PathBuf, data: PathBuf, store: DeviceStore,
    peer: String, id: astrion_remote_device::identity::DeviceInfo,
    share: String, activation: Uuid, binding: Uuid, worktree: Option<String>, sessions: ProcessSessions,
}
impl Target {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("astrion-review-target-{}",Uuid::new_v4()));
        let root = base.join("target-b"); let data = base.join("data");
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let store = DeviceStore::open(&data).unwrap();
        let keys = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let peer = B64.encode(Ed25519KeyPair::from_pkcs8(keys.as_ref()).unwrap().public_key());
        rusqlite::Connection::open(data.join("device.sqlite3")).unwrap().execute(
            "INSERT INTO identity VALUES(1,'https://test.invalid','B','B','test',?)", [keys.as_ref()]).unwrap();
        store.set_policy(ExecutionPolicy { allow_direct:true, allow_single_full_access:true }).unwrap();
        let id = store.info().unwrap().unwrap();
        let share = store.add_share("target",&root).unwrap();
        let activation = Uuid::parse_str(&share.activation).unwrap();
        let sessions = ProcessSessions::default();
        sessions.configure(&base.join("deploy"),&data).unwrap();
        Self { base, root, data, store, peer, id, share:share.id, activation, binding:Uuid::new_v4(), worktree:None, sessions }
    }
    fn request(&self, review: Uuid, arguments: Value) -> Value {
        let environment = Environment { execution_mode:"direct".into(), network_access:"full".into() };
        let proof = EditAuthorization {
            target:"B".into(), share:Uuid::parse_str(&self.share).unwrap(), activation:self.activation,
            binding:self.binding, call:Uuid::new_v4().to_string(), environment:environment.clone(),
            expected:FileVersion::Missing, worktree:self.worktree.clone(), tool:"remote_process".into(),
            arguments_sha256:EditAuthorization::hash_arguments(&arguments).unwrap(),
            expires_at:SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()+VALID_SECONDS,
        };
        let signature = self.store.sign_file_edit(&self.id,&proof).unwrap();
        json!({"operation":"remote_process","arguments":arguments,"binding_id":self.binding,
            "_peer":self.peer,"_recipient":"B","environment":environment,"activation":self.activation,
            "operation_id":proof.call,"worktree":self.worktree,"authorization":proof,"signature":signature,"review_id":review})
    }
    fn execute(&self, request: &Value) -> io::Result<Value> {
        self.sessions.execute(&self.store,"target-ws",&self.root,&self.data,&self.share,self.activation,request)
    }
    async fn run(&self, command: &str) -> Value {
        let review=Uuid::new_v4(); let job=Uuid::new_v4();
        let request=self.request(review,json!({"tool":"run_command","call":{"command":command,"timeout":60},"job":job,"write":false,"review_id":review}));
        let mut result=self.execute(&request).unwrap();
        for _ in 0..100 {
            if result["pending"]!=true { break; }
            tokio::time::sleep(Duration::from_millis(30)).await;
            result=self.execute(&json!({"operation":"process_result","binding_id":self.binding,"_peer":self.peer,"job":job,"review_id":review})).unwrap();
        }
        assert_ne!(result["pending"],true,"{result}");
        self.execute(&json!({"operation":"process_cancel","binding_id":self.binding,"_peer":self.peer,"job":job,"review_id":review})).unwrap();
        assert!(self.sessions.state().unwrap().sessions.keys().all(|key|key.owner.actor.is_none()));
        result
    }
}
impl Drop for Target { fn drop(&mut self) { let _=fs::remove_dir_all(&self.base); } }

#[tokio::test]
async fn remote_review_target_uses_its_cwd_and_denies_writes_even_under_direct_full() {
    let target=Target::new();
    fs::write(target.root.join("marker.txt"),"ONLY_ON_TARGET_B").unwrap();
    let result=target.run("pwd; cat marker.txt").await;
    assert_eq!(result["success"],true,"{result}");
    let output=result["output"].as_str().unwrap();
    assert!(output.contains("ONLY_ON_TARGET_B"),"{result}");
    assert!(output.contains(target.root.to_str().unwrap()),"{result}");
    let result=target.run("printf denied > forbidden.txt").await;
    assert!(!target.root.join("forbidden.txt").exists(),"{result}");
}

#[tokio::test]
async fn remote_review_target_rejects_signed_escalations() {
    let target=Target::new();
    for patch in [json!({"request_full_access":true}),json!({"run_in_background":true}),json!({"modified_files":["x"]}),json!({"timeout":61})] {
        let review=Uuid::new_v4();
        let mut call=json!({"command":"pwd","timeout":60});
        call.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        let request=target.request(review,json!({"tool":"run_command","call":call,"job":Uuid::new_v4(),"write":false,"review_id":review}));
        assert!(target.execute(&request).is_err(),"{patch}");
    }
    let review=Uuid::new_v4();
    let request=target.request(review,json!({"tool":"run_command","call":{"command":"pwd","timeout":60},"job":Uuid::new_v4(),"write":true,"review_id":review}));
    assert!(target.execute(&request).is_err());
}

#[tokio::test]
async fn remote_review_target_runs_inside_registered_worktree() {
    let mut target=Target::new();
    for args in [vec!["init","-b","main"],vec!["-c","user.name=Fixture","-c","user.email=fixture@example.test","commit","--allow-empty","-m","fixture"],vec!["worktree","add",".astrion/worktrees/review","-b","review"]] {
        let result=std::process::Command::new("git").args(args).current_dir(&target.root)
            .env("GIT_CONFIG_GLOBAL","/dev/null").output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    }
    target.worktree=Some(".astrion/worktrees/review".into());
    let tree=target.root.join(target.worktree.as_ref().unwrap());
    fs::write(tree.join("marker.txt"),"WORKTREE_ONLY").unwrap();
    let result=target.run("pwd; cat marker.txt").await;
    assert_eq!(result["success"],true,"{result}");
    assert!(result["output"].as_str().unwrap().contains(tree.to_str().unwrap()),"{result}");
    assert!(result["output"].as_str().unwrap().contains("WORKTREE_ONLY"),"{result}");
}

#[tokio::test]
async fn remote_review_actor_cleanup_preserves_main_command() {
    let target=Target::new();
    let job=Uuid::new_v4();
    let request=target.request(Uuid::new_v4(),json!({"tool":"run_command","call":{"command":"sleep 2; printf MAIN_COMPLETED","timeout":10},"job":job,"write":false}));
    assert_eq!(target.execute(&request).unwrap()["pending"],true);
    let review=target.run("printf REVIEW_COMPLETED").await;
    assert_eq!(review["success"],true,"{review}");
    let query=json!({"operation":"process_result","binding_id":target.binding,"_peer":target.peer,"job":job});
    let mut result=target.execute(&query).unwrap();
    for _ in 0..100 {
        if result["pending"]!=true { break; }
        tokio::time::sleep(Duration::from_millis(30)).await;
        result=target.execute(&query).unwrap();
    }
    assert_eq!(result["success"],true,"{result}");
    assert!(result["output"].as_str().unwrap().contains("MAIN_COMPLETED"),"{result}");
}
