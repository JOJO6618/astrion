use serde_json::{Value, json};

pub(super) const PAGE_FRAMES: usize = 12;
pub(super) const AUDIO_SECONDS: f64 = 60.0;

pub(crate) fn definition(name: &str) -> Value {
    let mut tool = super::super::media::definition(name);
    let f = &mut tool["function"];
    let prefix = if name == super::super::media::READ {
        "图片仍按路径直接读取。"
    } else {
        ""
    };
    f["description"] = json!(format!(
        "{prefix}按需查看本地 MP4、MOV、MKV、AVI、WebM。只传路径仅查元数据。用 modalities 选择带时间戳的画面或原声。先稀疏浏览，按需提高局部采样率或分辨率。每页最多 {PAGE_FRAMES} 帧或 {AUDIO_SECONDS} 秒音频。"
    ));
    f["strict"] = json!(false);
    let dimension = json!({"type":"integer","minimum":16,"maximum":2048});
    f["parameters"] = json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{
        "intent":{"type":"string","description":"用不超过15个字向用户说明查看目的"},
        "path":{"type":"string","description":"工作区相对路径或已授权的绝对路径"},
        "start":{"type":"number","minimum":0,"description":"起始秒数，包含，默认 0"},
        "end":{"type":"number","exclusiveMinimum":0,"description":"结束秒数，不含，须大于 start，默认到片尾"},
        "fps":{"type":"number","exclusiveMinimum":0,"maximum":60,"description":"每秒取帧数，可用小数，默认 1"},
        "resolution":{"anyOf":[dimension,{"type":"object","properties":{"width":dimension,"height":dimension},"required":["width","height"],"additionalProperties":false}],"description":"等比例缩放的短边上限，默认 360 像素。也可指定精确宽高"},
        "modalities":{"type":"array","items":{"type":"string","enum":["frames","audio"]},"maxItems":2,"uniqueItems":true,"description":"frames 看画面，audio 听原声，可同时指定。省略或 [] 仅查元数据"},
        "cursor":{"type":"string","description":"继续读取时原样传入 next_cursor，保留其他参数"}
    }});
    tool
}

#[derive(Debug)]
pub(super) struct Request {
    pub start: f64,
    pub end: f64,
    pub fps: f64,
    pub size: (u32, u32),
    pub frames: bool,
    pub audio: bool,
    pub page: u32,
    pub key: String,
}

fn number(args: &Value, field: &str, fallback: f64) -> Result<f64, String> {
    if args[field].is_null() {
        return Ok(fallback);
    }
    args[field]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{field} 必须是有限数字。"))
}

fn dimension(n: &Value) -> Result<u32, String> {
    n.as_u64()
        .filter(|v| (16..=2048).contains(v))
        .map(|v| v as u32)
        .ok_or_else(|| "分辨率必须是 16 到 2048 的整数。".into())
}

impl Request {
    pub fn parse(args: &Value, info: &super::Info, hash: &str) -> Result<Self, String> {
        let modes = match &args["modalities"] {
            Value::Null => &[][..],
            Value::Array(items) => items.as_slice(),
            _ => return Err("modalities 必须是数组。".into()),
        };
        let frames = modes.iter().any(|m| m == "frames");
        let audio = modes.iter().any(|m| m == "audio");
        if modes.len() != usize::from(frames) + usize::from(audio) {
            return Err("仅支持 frames 和 audio，不可重复。".into());
        }
        let start = number(args, "start", 0.)?;
        let end = number(args, "end", info.duration)?.min(info.duration);
        let fps = number(args, "fps", 1.)?;
        if start < 0. || start >= end {
            return Err("视频时间范围无效，起点必须在片内且早于终点。".into());
        }
        if !(fps > 0. && fps <= 60.) {
            return Err("fps 必须大于 0 且不超过 60。".into());
        }
        let res = &args["resolution"];
        let size = if res.is_object() {
            (dimension(&res["width"])?, dimension(&res["height"])?)
        } else {
            let limit = if res.is_null() { 360 } else { dimension(res)? };
            let ratio = (limit as f64 / info.width.min(info.height) as f64).min(1.);
            (
                (info.width as f64 * ratio).round() as u32,
                (info.height as f64 * ratio).round() as u32,
            )
        };
        if size.0.max(size.1) > 8192 || u64::from(size.0) * u64::from(size.1) > 8_388_608 {
            return Err("画面过大，请降低 resolution。".into());
        }
        let identity = json!([hash, args["path"], start, end, fps, size, frames, audio]);
        let key = crate::conversation_transfer::sha256(identity.to_string().as_bytes());
        let page = match &args["cursor"] {
            Value::Null => 0,
            token => token
                .as_str()
                .and_then(|s| s.split_once('.'))
                .filter(|(k, _)| *k == key)
                .and_then(|(_, s)| s.parse::<u32>().ok())
                .filter(|n| *n > 0 && (frames || audio))
                .ok_or("游标无效，文件或读取参数已变化。")?,
        };
        Ok(Self {
            start,
            end,
            fps,
            size,
            frames,
            audio,
            page,
            key,
        })
    }

    pub fn window(&self, has_audio: bool) -> Result<(f64, f64, usize), String> {
        let audio = self.audio && has_audio;
        let stride = if self.frames {
            PAGE_FRAMES as f64 / self.fps
        } else {
            AUDIO_SECONDS
        };
        let stride = if audio {
            stride.min(AUDIO_SECONDS)
        } else {
            stride
        };
        let begin = if self.page == 0 {
            self.start
        } else {
            self.start + self.page as f64 * stride
        };
        let end = self.end.min(self.start + (self.page as f64 + 1.) * stride);
        if begin >= end || self.page == u32::MAX {
            return Err("游标已超出视频范围。".into());
        }
        let count = if self.frames {
            // An audio page boundary need not coincide with the sampling grid.
            let before = |t: f64| {
                if t <= self.start {
                    0
                } else {
                    (((t - self.start) * self.fps - 1e-8).ceil() as usize).max(1)
                }
            };
            before(end).saturating_sub(before(begin)).min(PAGE_FRAMES)
        } else {
            0
        };
        Ok((begin, end, count))
    }
}
