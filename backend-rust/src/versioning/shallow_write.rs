use std::{io, path::Path};

use cap_std::fs::Dir;

use super::{
    files, open_data_directory,
    shallow::{History, backup_name},
    transaction::{self, FileState, Scope, Transaction},
};

const STATE: &str = "state.jsonl";
pub(super) const DIRECTORY: &str = "shallow_backups";

pub(super) fn restore(
    history: &History,
    root: &Path,
    data: &Path,
    message_id: &str,
    tx: &mut Transaction<'_>,
) -> io::Result<()> {
    let snapshot = history
        .snapshots
        .iter()
        .find(|snapshot| snapshot.message_id == message_id)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Shallow checkpoint state is missing",
            )
        })?;
    let workspace = open_data_directory(root)?;
    for (path, backup) in &snapshot.tracked_file_backups {
        let path = relative_path(root, data, path)?;
        let saved = read_blob(&history.directory, backup.backup_file_name.as_deref())?;
        #[cfg(unix)]
        let mode = Some(
            match backup
                .other
                .get("file_mode")
                .and_then(serde_json::Value::as_u64)
            {
                Some(mode) => mode as u32 & 0o777,
                None => transaction::capture(&workspace, &path, true)?
                    .and_then(|file| file.mode)
                    .unwrap_or(0o644),
            },
        );
        #[cfg(not(unix))]
        let mode = None;
        tx.change(
            Scope::Workspace,
            &path,
            saved.map(|bytes| FileState::workspace(bytes, mode)),
        )?;
    }
    Ok(())
}

pub(super) fn save_branch(
    history: &History,
    id: &str,
    retained: &[String],
    copy: bool,
    tx: &mut Transaction<'_>,
) -> io::Result<()> {
    let snapshots: Vec<_> = history
        .snapshots
        .iter()
        .filter(|row| retained.contains(&row.message_id))
        .collect();
    tx.put(
        &format!("{id}/{DIRECTORY}/{STATE}"),
        files::encode_rows(&snapshots)?,
    )?;
    if copy {
        for entry in history.directory.entries()? {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(name) = name.to_str().filter(|name| backup_name(name).is_some()) {
                let bytes =
                    read_blob(&history.directory, Some(name))?.ok_or_else(invalid_backup)?;
                tx.put(&format!("{id}/{DIRECTORY}/{name}"), bytes)?;
            }
        }
    }
    Ok(())
}

fn read_blob(dir: &Dir, name: Option<&str>) -> io::Result<Option<Vec<u8>>> {
    let Some(name) = name else { return Ok(None) };
    if backup_name(name).is_none() {
        return Err(invalid_backup());
    }
    files::read(dir, name)?.map(Some).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "Shallow checkpoint backup is missing",
        )
    })
}

pub(super) fn relative_path(root: &Path, data: &Path, raw: &str) -> io::Result<String> {
    let native = if cfg!(windows) {
        raw.replace('\\', "/")
    } else {
        raw.to_owned()
    };
    let path = Path::new(&native);
    let relative = if path.is_absolute() {
        path.strip_prefix(root).map_err(|_| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Versioning file lies outside the current execution root",
            )
        })?
    } else {
        path
    };
    let relative = relative.to_str().ok_or_else(invalid_backup)?;
    transaction::validate_path(relative, true)?;
    if root.join(relative).starts_with(data) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Versioning file lies inside runtime storage",
        ));
    }
    Ok(relative.to_owned())
}

fn invalid_backup() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid shallow backup reference",
    )
}
