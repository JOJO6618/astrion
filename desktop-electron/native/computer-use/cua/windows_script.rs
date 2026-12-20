//! One-shot Windows script process. This mode never creates a driver registry.
//! The only host operation is a round trip to Astrion's ordinary step dispatcher.
use super::{
    engine, MAX_MAX_CALLS, MAX_SCRIPT_BYTES, MAX_TIMEOUT_MS, MEMORY_BYTES, STACK_BYTES,
    THREAD_STACK_BYTES,
};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Read, Write},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

const MAX_STEP: usize = 512 * 1024;

fn read(input: &mut impl BufRead, limit: u64) -> io::Result<Value> {
    let mut line = String::new();
    input.take(limit).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_str(&line)?)
}
fn send(row: Value) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{row}")?;
    out.flush()
}
fn failed(code: &str) -> io::Result<()> {
    send(json!({"done":{"error":code}}))
}

pub fn run() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let request = read(&mut input, MAX_STEP as u64)?;
    let Some(source) = request["script"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_SCRIPT_BYTES)
    else {
        return failed("invalid_script");
    };
    let source = source.to_owned();
    let limits = engine::Limits {
        deadline: Instant::now() + Duration::from_millis(MAX_TIMEOUT_MS),
        max_calls: MAX_MAX_CALLS,
        memory_bytes: MEMORY_BYTES,
        stack_bytes: STACK_BYTES,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let worker = std::thread::Builder::new()
        .stack_size(THREAD_STACK_BYTES)
        .spawn(move || {
            engine::run(
                &source,
                "astrion-windows",
                limits,
                Arc::new(AtomicBool::new(false)),
                tx,
            )
        })?;
    while let Some(call) = rx.blocking_recv() {
        if call.op != "astrion_step" || call.args.to_string().len() > MAX_STEP {
            return failed("invalid_script_step");
        }
        send(json!({"step":call.args}))?;
        let result = read(&mut input, 16 * 1024 * 1024)?;
        if call.reply.send(Ok(result)).is_err() {
            break;
        }
    }
    match worker.join().map_err(|_| io::ErrorKind::Other)?.result {
        Ok(value) if value.to_string().len() <= MAX_STEP => send(json!({"done":{"value":value}})),
        Ok(_) => failed("script_result_too_large"),
        Err(err) => failed(&err.message.chars().take(500).collect::<String>()),
    }
}
