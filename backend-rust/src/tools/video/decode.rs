//! No model-controlled filenames, protocols, filters or environment reach FFmpeg.
use super::Info;
use serde_json::Value;
use std::{
    fs::File,
    io::{Seek, SeekFrom},
    path::PathBuf,
    process::Stdio,
};
use tokio::{io::AsyncReadExt, process::Command};

fn executable(name: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let parent = exe.parent().ok_or("无法定位程序目录。")?;
    let bundled = parent.join("video-tools").join(&file);
    if bundled.is_file() {
        return Ok(bundled);
    }
    if parent.ends_with("runtime/rust") {
        return Err(format!("安装包缺少 {name}。"));
    }
    // Source Host installations may use the locally installed media tools.
    #[cfg(unix)]
    for bin in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let path = PathBuf::from(bin).join(&file);
        if path.is_file() {
            return Ok(path);
        }
    }
    #[cfg(windows)]
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths).filter(|p| p.is_absolute()) {
            if dir.join(&file).is_file() {
                return Ok(dir.join(&file));
            }
        }
    }
    Err(format!("找不到 {name}，请安装支持 fd 协议的 FFmpeg。"))
}

async fn run(
    file: &mut File,
    probe: bool,
    offset: f64,
    args: &[&str],
    limit: usize,
) -> Result<Vec<u8>, String> {
    let name = if probe { "ffprobe" } else { "ffmpeg" };
    let mut cmd = Command::new(executable(name)?);
    cmd.env_clear().kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000);
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
    }
    cmd.args([
        "-v",
        "error",
        "-max_alloc",
        "134217728",
        "-threads",
        "2",
        "-protocol_whitelist",
        "fd",
        "-format_whitelist",
        "mov,matroska,webm,avi",
    ]);
    if !probe {
        cmd.args([
            "-nostdin",
            "-filter_threads",
            "2",
            "-ss",
            &format!("{offset:.9}"),
            "-i",
            "fd:",
        ]);
    }
    cmd.args(args);
    if probe {
        cmd.arg("fd:");
    } else {
        cmd.arg("pipe:1");
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "视频文件无法定位。")?;
    let input = file.try_clone().map_err(|_| "无法复制视频句柄。")?;
    let mut child = cmd
        .stdin(Stdio::from(input))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 {name}：{e}"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .ok_or("读取视频输出失败。")?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "视频解码输出读取失败。")?;
    if bytes.len() > limit {
        let _ = child.kill().await;
        return Err("本页媒体过大，请降低分辨率或缩短读取范围。".into());
    }
    if !child.wait().await.is_ok_and(|s| s.success()) || bytes.is_empty() {
        return Err(format!(
            "{name} 未能读取指定内容。请检查视频格式、编码和时间范围。"
        ));
    }
    Ok(bytes)
}

pub(super) async fn probe(file: &mut File) -> Result<Info, String> {
    let bytes=run(file,true,0., &["-show_entries","format=duration:stream=codec_type,width,height,avg_frame_rate,r_frame_rate,duration:stream_disposition=attached_pic:stream_side_data=rotation","-of","json"],256*1024).await?;
    let meta: Value = serde_json::from_slice(&bytes).map_err(|_| "视频元数据格式无效。")?;
    let streams = meta["streams"].as_array().ok_or("视频流不存在。")?;
    let v = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .ok_or("没有可用的视频画面。")?;
    let duration = [&v["duration"], &meta["format"]["duration"]]
        .into_iter()
        .filter_map(|s| s.as_str()?.parse::<f64>().ok())
        .find(|d| d.is_finite() && *d > 0.)
        .ok_or("无法确定视频时长。")?;
    let fps = ["avg_frame_rate", "r_frame_rate"]
        .into_iter()
        .filter_map(|key| {
            let (a, b) = v[key].as_str()?.split_once('/')?;
            Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
        })
        .find(|f| f.is_finite() && *f > 0.);
    let dim = |key: &str| {
        v[key]
            .as_u64()
            .filter(|n| (1..=16384).contains(n))
            .map(|n| n as u32)
            .ok_or("视频尺寸无效或超过解码限制。")
    };
    let (mut width, mut height) = (dim("width")?, dim("height")?);
    if v["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|s| {
            s["rotation"]
                .as_i64()
                .is_some_and(|a| a.rem_euclid(180) == 90)
        })
    {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Info {
        duration,
        width,
        height,
        fps,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}

pub(super) async fn frame(
    file: &mut File,
    time: f64,
    (width, height): (u32, u32),
    limit: usize,
) -> Result<Vec<u8>, String> {
    let filter = format!("scale={width}:{height},setsar=1");
    run(
        file,
        false,
        time,
        &[
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            &filter,
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
        ],
        limit,
    )
    .await
}

pub(super) async fn audio(file: &mut File, start: f64, end: f64) -> Result<Vec<u8>, String> {
    let duration = format!("{:.9}", end - start);
    let pcm = run(
        file,
        false,
        start,
        &[
            "-map",
            "0:a:0",
            "-t",
            &duration,
            "-ac",
            "1",
            "-ar",
            "24000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
        ],
        3_000_000,
    )
    .await?;
    let len = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend(b"RIFF");
    wav.extend((36 + len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(24000u32.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(len.to_le_bytes());
    wav.extend(pcm);
    Ok(wav)
}
