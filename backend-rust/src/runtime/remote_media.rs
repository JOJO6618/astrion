use crate::{
    runtime::{Runtime, guidance::media::store_verified_media},
    tools::shared_media,
};
use astrion_remote_device::session::Binding;
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::path::Path;

impl Runtime {
    pub(in crate::runtime) async fn read_remote_media(
        &self,
        task: &str,
        binding: &Binding,
        name: &str,
        args: &Value,
        data: &Path,
    ) -> Result<Value, String> {
        let (bytes, mime, kind, path) = self.fetch_remote_media(task, binding, name, args).await?;
        let data = data.to_owned();
        let mut reference = tokio::task::spawn_blocking(move || {
            store_verified_media(&data, &bytes, mime, kind, None)
        })
        .await
        .map_err(|e| e.to_string())??;
        reference["remote_source"] = json!({"device":binding.target.device_name,"workspace":binding.target.name,"path":path});
        Ok(
            json!({"success":true,"size":reference["size"],"media_ref":reference,"message":"远程项目媒体已附加。"}),
        )
    }

    pub(in crate::runtime) async fn fetch_remote_media(
        &self,
        task: &str,
        binding: &Binding,
        name: &str,
        args: &Value,
    ) -> Result<(Vec<u8>, &'static str, &'static str, String), String> {
        let path = args["path"].as_str().ok_or("缺少项目媒体路径。")?;
        let host = self.remote_host.as_ref().ok_or("远程工作区不可用。")?;
        let (workspace, root, conversation) = self.remote_location(task)?;
        let (workspace, root, conversation) = (workspace.as_str(), root.as_path(), conversation.as_str());
        fetch_chunks(path, name, |mut request| async move {
            request["environment"] = json!(binding.environment);
            host.request_bound(workspace, root, conversation, binding, &request).await.map_err(|error| error.to_string())
        }).await
    }
}

pub(in crate::runtime) async fn fetch_chunks<F>(
    path: &str, name: &str, mut request: impl FnMut(Value) -> F,
) -> Result<(Vec<u8>, &'static str, &'static str, String), String>
where F: Future<Output = Result<Value, String>> + Send {

    let (kind, mime, limit) = shared_media::format(path, name).ok_or("不支持的远程项目媒体路径或类型。")?;
        let mut bytes = Vec::new();
        let mut total = None;
        let mut hash = None;
        loop {
            let offset = bytes.len();
            let reply = request(json!({"operation":name,"arguments":{"path":path},"offset":offset})).await?;
            if reply["success"] != true {
                return Err(reply["error"]
                    .as_str()
                    .unwrap_or("无法读取项目媒体。")
                    .to_owned());
            }
            let size = reply["size"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n <= limit && *n > offset)
                .ok_or("远程媒体长度无效。")?;
            if reply["offset"].as_u64() != Some(offset as u64) || total.is_some_and(|n| size != n) {
                return Err("传输过程中远程媒体已变化。".into());
            }
            if offset == 0 {
                hash = Some(
                    reply["sha256"]
                        .as_str()
                        .filter(|h| h.len() == 44)
                        .ok_or("缺少媒体摘要。")?
                        .to_owned(),
                );
                total = Some(size);
                bytes.try_reserve_exact(size).map_err(|e| e.to_string())?;
            }
            let count = shared_media::CHUNK.min(size - offset);
            let encoded = reply["bytes"]
                .as_str()
                .filter(|s| s.len() == count.div_ceil(3) * 4)
                .ok_or("媒体片段长度无效。")?;
            let chunk = STANDARD.decode(encoded).map_err(|e| e.to_string())?;
            if chunk.len() != count {
                return Err("媒体片段长度无效。".into());
            }
            bytes.extend_from_slice(&chunk);
            if bytes.len() == size {
                break;
            }
        }
        if hash != Some(STANDARD.encode(digest(&SHA256, &bytes))) {
            return Err("传输过程中远程媒体已变化。".into());
        }
        Ok((bytes, mime, kind, path.into()))
}
