//! Optional wire encoding of an already-authorized conversation snapshot.
//! Only row fingerprints survive the request. The display, task, controls and
//! absolute event cursor are always from the same fresh snapshot as the rows.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::digest::{Context, SHA256};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    io::{self, Write},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(serde::Deserialize)]
pub(crate) struct SyncQuery {
    pub(crate) mobile_sync: Option<String>,
}

type Fingerprint = [u8; 32];

struct Writer(Context);
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn fingerprint(value: &Value) -> Option<Fingerprint> {
    let mut writer = Writer(Context::new(&SHA256));
    serde_json::to_writer(&mut writer, value).ok()?;
    writer.0.finish().as_ref().try_into().ok()
}

struct Entry {
    scope: Fingerprint,
    version: String,
    rows: Arc<[Fingerprint]>,
    touched: Instant,
}

// This cache accelerates the common case. A v2 phone can also reconcile
// against the current authorized snapshot when this process has restarted.
#[derive(Default)]
struct Index {
    entries: VecDeque<Entry>,
    bytes: usize,
}
const INDEX_BYTES: usize = 64 * 1024 * 1024;
const LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
static INDEX: LazyLock<Mutex<Index>> = LazyLock::new(Default::default);

impl Index {
    fn record(&mut self, requested: &str, mut current: Entry) -> Option<Arc<[Fingerprint]>> {
        let now = Instant::now();
        while self
            .entries
            .front()
            .is_some_and(|e| now.duration_since(e.touched) >= LIFETIME)
        {
            self.pop();
        }
        let base = if requested == current.version {
            Some(current.rows.clone())
        } else {
            self.entries
                .iter()
                .rev()
                .find(|e| e.scope == current.scope && e.version == requested)
                .map(|e| e.rows.clone())
        };
        if let Some(position) = self
            .entries
            .iter()
            .position(|e| e.version == current.version && e.scope == current.scope)
        {
            let mut prior = self.entries.remove(position).expect("existing revision");
            prior.touched = now;
            self.entries.push_back(prior);
        } else {
            let bytes = std::mem::size_of_val(&current.rows[..]);
            if bytes <= INDEX_BYTES {
                while self.entries.len() >= 4096 || self.bytes + bytes > INDEX_BYTES {
                    self.pop();
                }
                self.bytes += bytes;
                current.touched = now;
                self.entries.push_back(current);
            }
        }
        base
    }

    fn pop(&mut self) {
        if let Some(e) = self.entries.pop_front() {
            self.bytes -= std::mem::size_of_val(&e.rows[..]);
        }
    }
}

// [source offset, length] copies consecutive rows from the authenticated
// base. -1 consumes the next changed rows in the ordinary messages field.
// Omissions remove rows and non-monotonic offsets preserve reorders/branches.
fn delta(
    messages: &mut Vec<Value>,
    current: &[Fingerprint],
    old: &[Fingerprint],
) -> Vec<(i64, usize)> {
    if old == current {
        messages.clear();
        return if old.is_empty() {
            vec![]
        } else {
            vec![(0, old.len())]
        };
    }
    let mut prefix = 0;
    while prefix < current.len().min(old.len()) && current[prefix] == old[prefix] {
        prefix += 1;
    }
    let mut positions = HashMap::<Fingerprint, Vec<usize>>::new();
    for i in (prefix..old.len()).rev() {
        positions.entry(old[i]).or_default().push(i);
    }
    let mut runs: Vec<(i64, usize)> = Vec::new();
    let mut index = 0;
    messages.retain(|_| {
        let source = if index < prefix {
            index as i64
        } else {
            positions
                .get_mut(&current[index])
                .and_then(Vec::pop)
                .map_or(-1, |i| i as i64)
        };
        index += 1;
        if let Some((start, count)) = runs.last_mut()
            && ((*start < 0 && source < 0) || (*start >= 0 && source == *start + *count as i64))
        {
            *count += 1;
        } else {
            runs.push((source, 1));
        }
        source < 0
    });
    runs
}

fn revision(scope: &Fingerprint, rows: &[Fingerprint]) -> String {
    let mut hash = Context::new(&SHA256);
    hash.update(scope);
    for row in rows {
        hash.update(row);
    }
    URL_SAFE_NO_PAD.encode(hash.finish().as_ref())
}

fn identities(rows: &[Fingerprint]) -> Vec<String> {
    rows.iter()
        .map(|digest| URL_SAFE_NO_PAD.encode(digest))
        .collect()
}

// The phone specifies ascending, non-overlapping intervals of rows missing
// locally. They can only select rows already present in this exact snapshot.
fn select_rows(messages: &mut Vec<Value>, spec: &str) -> bool {
    if spec.is_empty() || spec.len() > 1536 {
        return false;
    }
    let mut ranges = Vec::new();
    let mut cursor = 0;
    for pair in spec.split('_') {
        let Some((left, size)) = pair.split_once('-') else {
            return false;
        };
        let (Ok(left), Ok(size)) = (left.parse::<usize>(), size.parse::<usize>()) else {
            return false;
        };
        if left < cursor || size == 0 || left >= messages.len() || size > messages.len() - left {
            return false;
        }
        cursor = left + size;
        ranges.push(left..cursor);
    }
    let mut selected = Vec::new();
    for range in ranges {
        selected.extend(messages[range].iter_mut().map(Value::take));
    }
    *messages = selected;
    true
}

pub(crate) fn encode(view: &mut Value, query: Option<&str>) {
    let Some(value) = query.filter(|s| s.len() <= 1600) else {
        return;
    };
    let fields = value.split('.').collect::<Vec<_>>();
    let (v2, requested, prior_len, selection) = match fields.as_slice() {
        ["v1"] => (false, "", None, None),
        ["v1", token] if token.len() == 43 => (false, *token, None, None),
        ["v2"] => (true, "", None, None),
        ["v2", token, len] if token.len() == 43 => (true, *token, len.parse::<usize>().ok(), None),
        ["v2", token, "get", ranges] if token.len() == 43 => (true, *token, None, Some(*ranges)),
        _ => return,
    };
    let chat = view["document"].is_object();
    let scope = if chat {
        let Some(id) = view["document"]["id"].as_str() else {
            return;
        };
        json!(["chat", id])
    } else {
        let (Some(ws), Some(id)) = (
            view["workspace_id"].as_str(),
            view["conversation_id"].as_str(),
        ) else {
            return;
        };
        json!(["agent", ws, id])
    };
    let Some(scope) = fingerprint(&scope) else {
        return;
    };
    let doc = if chat {
        &mut view["document"]
    } else {
        &mut *view
    };
    let Some(messages) = doc.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    let mut current = Vec::with_capacity(messages.len());
    for message in messages.iter() {
        let Some(digest) = fingerprint(message) else {
            return;
        };
        current.push(digest);
    }
    let current: Arc<[Fingerprint]> = current.into();
    let version = revision(&scope, &current);
    let base = INDEX.lock().ok().and_then(|mut index| {
        index.record(
            requested,
            Entry {
                version: version.clone(),
                scope,
                rows: current.clone(),
                touched: Instant::now(),
            },
        )
    });
    let mut sync = json!({"version":version,"count":current.len()});
    if let Some(ranges) = selection {
        if version != requested {
            // Never splice rows of a later revision into an in-flight repair.
            messages.clear();
            sync["retry"] = json!(true);
        } else if select_rows(messages, ranges) {
            sync["selected"] = json!(ranges);
        } else {
            return;
        }
    } else {
        // After restart an append-only update still takes just one round trip.
        let old = base.as_deref().or_else(|| {
            let prefix = current.get(..prior_len?)?;
            (revision(&scope, prefix) == requested).then_some(prefix)
        });
        if let Some(old) = old {
            let runs = delta(messages, &current, old);
            if v2 {
                let mut offset = 0;
                let mut hashes = Vec::with_capacity(messages.len());
                for &(start, len) in &runs {
                    if start == -1 {
                        hashes.extend(identities(&current[offset..offset + len]));
                    }
                    offset += len;
                }
                sync["hashes"] = json!(hashes);
            }
            sync["base"] = json!(requested);
            sync["runs"] = json!(runs);
        } else if v2 && !requested.is_empty() {
            // Edits or a branch change with an evicted base. Send the ordered
            // identities first so the phone only asks for absent bodies.
            messages.clear();
            sync["base"] = json!(requested);
            sync["recover"] = json!(identities(&current));
        } else if v2 {
            sync["hashes"] = json!(identities(&current));
        }
    }
    view["mobile_history"] = sync;
}
