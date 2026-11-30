use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsRawFd, FromRawFd},
    path::Path,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

use crate::protocol::{
    DEFAULT_SOCKET, MAX_PACKET, Network, PROTOCOL_VERSION, Request, denied, invalid,
};

use super::{install_signal_handlers, stopping, transport::{PacketSocket, event, poll, result}};

/// This handle is inherited only by the fixed broker client. It is never part
/// of the sandbox request or command environment.
pub const CLEANUP_RECEIPT_FD: &str = "ASTRION_SANDBOX_CLEANUP_RECEIPT_FD";
pub const CLEANUP_RECEIPT: u8 = 1;

fn connect() -> io::Result<PacketSocket> {
    let connection = PacketSocket::connect(Path::new(DEFAULT_SOCKET), Duration::from_secs(6))?;
    if connection.credentials()?.uid != 0 {
        return Err(denied(
            "The sandbox helper peer is not the administrator service",
        ));
    }
    Ok(connection)
}

pub fn probe() -> io::Result<()> {
    let connection = connect()?;
    connection.send(&Request::Status {}, &[])?;
    let (reply, _) = connection.receive::<Value>(0)?;
    if reply["protocol"].as_u64() != Some(u64::from(PROTOCOL_VERSION))
        || reply["ready"].as_bool() != Some(true)
        || reply["network"] != serde_json::json!(Network::ALL)
    {
        return Err(denied(reply["error"].as_str().unwrap_or(
            "Unsupported sandbox helper. Upgrade the administrator-installed helper.",
        )));
    }
    Ok(())
}

pub fn run(encoded: &str) -> io::Result<i32> {
    if encoded.len() > MAX_PACKET.div_ceil(3) * 4 {
        return Err(invalid("Sandbox request exceeds the packet limit"));
    }
    let decoded = STANDARD
        .decode(encoded)
        .map_err(|_| invalid("Invalid sandbox request encoding"))?;
    if decoded.len() > MAX_PACKET {
        return Err(invalid("Sandbox request exceeds the packet limit"));
    }
    let request: Request = serde_json::from_slice(&decoded)?;
    let Request::Run(plan) = &request else {
        return Err(invalid("Expected a sandbox run request"));
    };
    plan.validate()?;
    let mut receipt = cleanup_receipt()?;
    if receipt.is_some() { install_signal_handlers()?; }
    let connection = connect()?;
    connection.timeout(Duration::from_secs(25))?;
    connection.send(&request, &[0, 1, 2])?;
    let mut deadline = Some(Instant::now() + Duration::from_secs(25));
    let mut cancelling = false;
    loop {
        if receipt.is_some() {
            if stopping() && !cancelling {
                // A readable controller socket already means cancellation to an
                // older broker. A newer broker replies after stopping the unit.
                let _ = connection.send(&serde_json::json!({"cancel": true}), &[]);
                cancelling = true;
            }
            let mut events = [event(connection.as_raw_fd())];
            poll(&mut events, 100)?;
            if events[0].revents == 0 {
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "Sandbox start timed out"));
                }
                continue;
            }
        }
        let (reply, _) = match connection.receive::<Value>(0) {
            Err(error) if receipt.is_some() && error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if let Some(error) = reply["error"].as_str() {
            eprintln!("Linux sandbox: {error}");
        }
        if let Some(code) = reply["exitcode"].as_i64() {
            if !(-127..=255).contains(&code) {
                return Err(invalid("Invalid sandbox exit code"));
            }
            let clean = reply["cleanup_confirmed"].as_bool().unwrap_or(
                !cancelling && reply["error"].is_null(),
            );
            if let Some(receipt) = &mut receipt && clean {
                receipt.write_all(&[CLEANUP_RECEIPT])?;
            }
            return Ok(if code >= 0 { code } else { 128 - code } as i32);
        }
        if reply["started"].as_bool() == Some(true) {
            deadline = None;
            connection.set_timeout(libc::SO_RCVTIMEO, Duration::ZERO)?;
        } else {
            return Err(invalid("Unexpected sandbox control reply"));
        }
    }
}

fn cleanup_receipt() -> io::Result<Option<File>> {
    let Some(raw) = std::env::var_os(CLEANUP_RECEIPT_FD) else { return Ok(None); };
    let fd = raw.to_str().and_then(|raw| raw.parse::<i32>().ok())
        .filter(|fd| *fd >= 10).ok_or_else(|| invalid("Invalid sandbox cleanup receipt descriptor"))?;
    result(unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) })?;
    // The trusted process supervisor transferred this valid descriptor to us.
    Ok(Some(unsafe { File::from_raw_fd(fd) }))
}
