use std::{collections::BTreeSet, fs, io, path::{Path, PathBuf}, process::Command};

use cap_fs_ext::{DirExt, MetadataExt};
use cap_std::{ambient_authority, fs::Dir};
use serde_json::Value;
use crate::tools::read_file::ReadFile;
use super::{ExecutionMode, FileMount};
mod protection;

#[cfg(test)]
#[path = "../../../test/2026-12-18_沙箱数据保护/policy.rs"]
mod data_protection_tests;

pub(crate) const DEFAULT_DENY_PATHS: &[&str] = &[
    "~/.ssh", "~/.aws", "~/.azure", "~/.gcp", "~/.google", "~/.kube", "~/.docker",
    "~/.gnupg", "~/.npmrc", "~/.netrc", "~/.pypirc", "~/.git-credentials", "~/.bash_history",
    "~/.zsh_history", "~/.psql_history", "~/.mysql_history", "~/.pgpass", "/Library/Keychains",
    "~/Library/Keychains",
];
pub(crate) const DEFAULT_DENY_REGEX: &str = r"^/.*\.env(\.[^/]*)?$";
pub(crate) const WINDOWS_DENY_PATHS: &[&str] = &[
    "~/.ssh", "~/.aws", "~/.azure", "~/.gcp", "~/.google", "~/.kube", "~/.docker",
    "~/.gnupg", "~/.npmrc", "~/.netrc", "~/.git-credentials",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Network {
    None,
    Restricted,
    Full,
}

impl Network {
    pub(crate) fn from_metadata(value: &Value) -> io::Result<Self> {
        match value {
            Value::Null => Ok(Self::Restricted),
            Value::String(value) if value == "restricted" => Ok(Self::Restricted),
            Value::String(value) if value == "none" => Ok(Self::None),
            Value::String(value) if value == "full" => Ok(Self::Full),
            _ => Err(denied("Invalid conversation network policy")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SandboxAccess {
    pub(crate) write: bool,
    pub(crate) network: Network,
}

#[derive(Clone)]
pub(crate) struct HostPolicy {
    pub(super) guard: std::sync::Arc<super::data_guard::DataGuard>,
    deploy: PathBuf,
    data: PathBuf,
    isolated: bool,
    assistant_workspaces: Vec<PathBuf>,
    assistant_writable: Vec<PathBuf>,
    assistant_readable: Vec<PathBuf>,
}

fn shell_script(script: Option<&str>) -> &str {
    script.unwrap_or("builtin printf '\\036ASTRION_TERMINAL_READY\\037'; exec /bin/bash --noprofile --norc -s")
}

fn clean_env(mut command: Command, cwd: &Path) -> Command {
    command.env_clear().current_dir(cwd)
        .env("PATH",std::env::var_os("PATH").unwrap_or_else(||"/usr/bin:/bin:/usr/sbin:/sbin".into()))
        .env("GIT_CONFIG_GLOBAL","/dev/null").env("PYTHONUNBUFFERED","1");
    for key in ["HOME","LANG","LC_ALL","LC_CTYPE","TMPDIR","TERM","SystemRoot","WINDIR"] {
        if let Some(value) = std::env::var_os(key) { command.env(key,value); }
    }
    command
}

impl HostPolicy {
    pub(crate) fn new(deploy: &Path, data: &Path) -> io::Result<Self> {
        fs::create_dir_all(deploy)?;
        let guard = super::data_guard::for_host(data, deploy)?;
        Ok(Self { guard, deploy: deploy.canonicalize()?, data: data.canonicalize()?, isolated: false, assistant_workspaces:Vec::new(),assistant_writable:Vec::new(),assistant_readable:Vec::new() })
    }

    pub(crate) fn isolate(&mut self) { self.isolated = true; }

    pub(crate) fn for_assistant(&self,workspaces:&[PathBuf],writable:&[PathBuf],readable:&[PathBuf])->Self {
        let mut policy=self.clone();policy.assistant_workspaces=workspaces.to_vec();policy.assistant_writable=writable.to_vec();policy.assistant_readable=readable.to_vec();policy
    }

    pub(crate) fn supports_processes(&self) -> bool {
        if std::env::var("HOST_SANDBOX_ENABLED").is_ok_and(|value| {
                matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off")
        }) {
            return false;
        }
        #[cfg(target_os = "linux")]
        return super::linux::helper_installed();
        #[cfg(windows)]
        return super::windows::helper_installed();
        #[cfg(not(any(target_os = "linux", windows)))]
        { cfg!(target_os = "macos") && Path::new("/usr/bin/sandbox-exec").is_file() }
    }

    pub(crate) fn deploy(&self) -> &Path { &self.deploy }

    pub(crate) fn supports_direct(&self) -> bool {
        #[cfg(windows)]
        return super::windows::system_program("cmd.exe").is_some();
        #[cfg(target_os = "linux")]
        return super::linux::ordinary_user() && Path::new("/bin/bash").is_file();
        #[cfg(not(any(windows, target_os = "linux")))]
        { cfg!(target_os = "macos") && Path::new("/bin/bash").is_file() }
    }

    pub(crate) fn terminal_allowed(&self) -> io::Result<bool> {
        terminal_allowed(&self.data)
    }

    pub(crate) fn validate_command(&self, command: &str) -> io::Result<()> {
        let config = blocking_config(&self.data)?;
        let enabled = config["enabled"] == true;
        let rules = strings(config.get("rules"))?;
        let command = command.to_lowercase();
        if enabled && rules.iter().any(|rule| command.contains(&rule.trim().to_lowercase())) {
            return Err(denied("Command is blocked by the current command policy"));
        }
        Ok(())
    }

    fn validate_declared_paths(
        &self, cwd: &Path, access: SandboxAccess, mode: ExecutionMode, fixed_write_root: Option<&Path>,
        paths: &[String], policy: &Value,
    ) -> io::Result<()> {
        if mode == ExecutionMode::Sandbox && !access.write {
            return Err(denied("modified_files requires command write permission"));
        }
        // Keep the archive inside the actual command cwd, the fixed child
        // write root (if any), and the file tool's workspace read capability.
        let reader = ReadFile::open(cwd, &self.data)?;
        let directory = Dir::open_ambient_dir(cwd, ambient_authority())?;
        'declared: for path in paths {
            let relative = reader.checked_relative_path(path).map_err(|error| denied(&error))?;
            if relative != Path::new(path) || path != path.trim() {
                return Err(denied("A modified_files path must keep its exact file name"));
            }
            let absolute = cwd.join(&relative);
            if mode == ExecutionMode::Sandbox { self.guard.check(&absolute)?; }
            if protected_prefix(&absolute, &self.deploy) || protected_prefix(&absolute, &self.data)
                || forbidden_path(&absolute, policy)?
            {
                return Err(denied("A modified_files path is protected by the Host path policy"));
            }
            if fixed_write_root.is_some_and(|root| !absolute.starts_with(root)) {
                return Err(denied("A modified_files path is outside the fixed command write directory"));
            }
            let mut directory = directory.try_clone()?;
            #[cfg(windows)]
            let mut current = cwd.to_path_buf();
            for component in relative.parent().expect("relative file path").components() {
                match directory.open_dir_nofollow(component.as_os_str()) {
                    Ok(child) => {
                        #[cfg(windows)]
                        {
                            current.push(component.as_os_str());
                            validate_windows_spelling(&current)?;
                        }
                        directory = child;
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue 'declared,
                    Err(error) => return Err(error),
                }
            }
            match directory.symlink_metadata(relative.file_name().expect("relative file name")) {
                Ok(metadata) if metadata.is_file() && metadata.nlink() == 1 => {
                    #[cfg(windows)]
                    validate_windows_spelling(&absolute)?;
                }
                Ok(_) => return Err(denied("modified_files must name regular files without links")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(crate) fn command(
        &self,
        workspace: &Path,
        cwd: &Path,
        access: SandboxAccess,
        mode: ExecutionMode,
        script: Option<&str>,
        fixed_write_root: Option<&Path>,
        include_memory: bool,
        attachments: &[FileMount],
        declared_paths: &[String],
    ) -> io::Result<Command> {
        if !(match mode { ExecutionMode::Sandbox => self.supports_processes(), ExecutionMode::Direct => self.supports_direct() }) {
            return Err(denied("The selected Host execution environment is unavailable"));
        }
        if workspace.parent().is_none()
            || !cwd.starts_with(workspace) || workspace.canonicalize()? != workspace || cwd.canonicalize()? != cwd
            || !cwd.is_dir()
        {
            return Err(denied("The bound execution directory is outside the sandbox scope"));
        }
        if let Some(root) = fixed_write_root
            && (mode != ExecutionMode::Sandbox || !access.write || !root.starts_with(workspace)
                || root.canonicalize()? != root || !root.is_dir())
        {
            return Err(denied("The fixed write directory is outside the sandbox scope"));
        }
        if mode == ExecutionMode::Sandbox {
            if self.isolated {
                if access.write { return Err(denied("Isolated batches are read-only")); }
            } else {
                self.guard.check(workspace)?;
                self.guard.check(cwd)?;
                if let Some(root) = fixed_write_root { self.guard.check(root)?; }
            }
            for file in attachments { self.guard.check(&file.path)?; }
        }
        let policy = if mode == ExecutionMode::Sandbox || !declared_paths.is_empty() {
            read_object(&self.deploy.join("host_sandbox_policy.json"))?
        } else {
            Value::Null
        };
        if !declared_paths.is_empty() {
            self.validate_declared_paths(cwd, access, mode, fixed_write_root, declared_paths, &policy)?;
        }
        #[cfg(windows)]
        {
            if mode == ExecutionMode::Direct {
                return super::windows::direct(cwd,script);
            }
            let protection::Grants { writable, readable, .. } = self.configured_paths(&policy, workspace, include_memory)?;
            let resolve = |paths: Vec<String>| paths.iter().map(|path| {
                let path = expand(path)?.canonicalize()?;
                path_text(&path).map(str::to_owned)
            }).collect::<io::Result<Vec<_>>>();
            let writable = if fixed_write_root.is_some() { Vec::new() } else { resolve(writable)? };
            let readable = resolve(readable)?;
            let masks = self.guard.masks(workspace, &readable)?;
            return super::windows::command(workspace,cwd,access,shell_script(script),readable,writable,fixed_write_root,attachments,declared_paths,&masks);
        }
        #[cfg(not(windows))]
        {
        let argv = ["/bin/bash","--noprofile","--norc","-c",shell_script(script)];
        #[cfg(target_os = "linux")]
        if mode == ExecutionMode::Sandbox {
            let protection::Grants { writable, readable, .. } = self.configured_paths(&policy, workspace, include_memory)?;
            let expand = |paths: Vec<String>| paths.iter().map(|path| {
                let path = expand(path)?;
                path_text(&path).map(str::to_owned)
            }).collect::<io::Result<Vec<_>>>();
            let writable = if fixed_write_root.is_some() { Vec::new() } else { expand(writable)? };
            let readable = expand(readable)?;
            let masks = self.guard.masks(workspace, &readable)?;
            return super::linux::command_argv(workspace, cwd, access, &argv, readable, writable,
                fixed_write_root, attachments, declared_paths, &masks);
        }
        let command = match mode {
            ExecutionMode::Sandbox => {
                let profile = self.profile(&policy, workspace, access, fixed_write_root, include_memory, attachments)?;
                let mut command = Command::new("/usr/bin/sandbox-exec");
                command.args(["-p",&profile]).args(argv);
                command
            }
            ExecutionMode::Direct => {
                let mut command = Command::new(argv[0]);
                command.args(&argv[1..]);
                command
            }
        };
        let mut command = clean_env(command,cwd);
        if let Some(root) = fixed_write_root { command.env("TMPDIR", root); }
        Ok(command)
        }
    }

    fn configured_paths(&self, policy: &Value, workspace: &Path, include_memory: bool)
        -> io::Result<protection::Grants> {
        // Fixed-input maintenance workers do not inherit account/workspace grants.
        if self.isolated { return self.grants(workspace, false, Vec::new(), Vec::new()); }
        let workspaces = match policy.get("workspaces") {
            None => None,
            Some(Value::Object(workspaces)) => Some(workspaces),
            _ => return Err(denied("Invalid workspace paths policy")),
        };
        let local = workspaces.and_then(|paths| workspace.to_str().and_then(|path| paths.get(path)));
        if local.is_some_and(|value| !value.is_object()) {
            return Err(denied("Invalid workspace paths policy"));
        }
        let mut writable = strings(policy.get("macos_writable_paths"))?;
        writable.extend(strings(local.and_then(|paths| paths.get("writable")))?);
        if let Some(paths) = std::env::var_os("HOST_SANDBOX_MACOS_WRITABLE_PATHS") {
            let paths = paths.into_string().map_err(|_| denied("Invalid configured sandbox write paths"))?;
            writable.extend(paths.split(',').map(str::trim).filter(|path| !path.is_empty()).map(str::to_owned));
        }
        let mut readable = strings(policy.get("macos_readable_extra_paths"))?;
        readable.extend(strings(local.and_then(|paths| paths.get("readable_extra")))?);
        for root in &self.assistant_workspaces {
            writable.push(path_text(root)?.to_owned());
            let local=workspaces.and_then(|paths|root.to_str().and_then(|root|paths.get(root)));
            writable.extend(strings(local.and_then(|paths|paths.get("writable")))?);
            readable.extend(strings(local.and_then(|paths|paths.get("readable_extra")))?);
        }
        self.grants(workspace, include_memory, writable, readable)
    }

    fn profile(&self, policy: &Value, workspace: &Path, access: SandboxAccess, fixed_write_root: Option<&Path>,
        include_memory: bool, attachments: &[FileMount]) -> io::Result<String> {
        let protection::Grants { mut writable, mut readable, builtin } = self.configured_paths(policy, workspace, include_memory)?;
        readable.extend([
            "/bin", "/sbin", "/usr", "/lib", "/System", "/Library/Apple",
            "/Library/Developer/CommandLineTools", "/Library/Preferences", "/Applications",
            "/etc", "/private/etc", "/dev", "/opt/homebrew",
        ].into_iter().map(str::to_owned));
        if !self.isolated {
            readable.extend(["/tmp", "/private/tmp", "/var", "/private/var"].into_iter().map(str::to_owned));
        }
        readable.push(path_text(workspace)?.to_owned());

        let mut profile = String::from("(version 1)\n(deny default)\n(allow sysctl-read)\n(allow process*)\n(allow mach-lookup (global-name \"com.apple.bsd.dirhelper\"))\n");
        let mut literals = BTreeSet::new();
        let mut subpaths = BTreeSet::new();
        for item in readable {
            let path = expand(&item)?;
            for form in std::iter::once(path.clone()).chain(canonical_if_present(&path)?) {
                literals.extend(form.ancestors().skip(1).map(Path::to_owned));
                subpaths.insert(form);
            }
        }
        for path in literals { rule(&mut profile, "allow file-read*", "literal", &path)?; }
        for path in subpaths { rule(&mut profile, "allow file-read*", "subpath", &path)?; }
        for attachment in attachments {
            let path = &attachment.path;
            for parent in path.ancestors().skip(1) {
                rule(&mut profile, "allow file-read-metadata", "literal", parent)?;
            }
            rule(&mut profile, "allow file-read*", "literal", path)?;
            if access.write {
                rule(&mut profile, "allow file-write-data", "literal", path)?;
            }
        }

        match access.network {
            Network::None => (),
            Network::Full => profile.push_str("(allow network-outbound)\n(allow network-inbound)\n"),
            Network::Restricted => profile.push_str(concat!(
                "(allow network-outbound (remote ip \"localhost:*\"))\n",
                "(allow network-bind (local ip \"localhost:*\"))\n",
                "(allow network-inbound (local ip \"localhost:*\"))\n",
            )),
        }
        rule(&mut profile, "allow file-write*", "literal", Path::new("/dev/null"))?;
        if access.write {
            if let Some(root) = fixed_write_root {
                writable = vec![path_text(root)?.to_owned()];
            } else {
                writable.extend([path_text(workspace)?.to_owned(), "/tmp".into(), "/private/tmp".into()]);
                if let Some(temp) = std::env::var_os("TMPDIR") {
                    let temp = PathBuf::from(temp);
                    if let Some(path) = canonical_if_present(&temp)?
                        && path.starts_with("/private/var/folders") && path.components().count() == 7
                        && path.file_name().is_some_and(|name| name == "T")
                        && let Some(parent) = path.parent()
                    {
                        writable.push(path_text(parent)?.to_owned());
                    }
                }
            }
            let mut write_paths = BTreeSet::new();
            for item in writable {
                let path = expand(&item)?;
                write_paths.insert(canonical_if_present(&path)?.unwrap_or(path));
            }
            for path in write_paths {
                rule(&mut profile, "allow file-write*", "subpath", &path)?;
                if access.network == Network::Restricted {
                    let quoted = quote(path_text(&path)?)?;
                    profile.push_str(&format!("(allow network-bind (local unix-socket (subpath {quoted})))\n(allow network-outbound (remote unix-socket (subpath {quoted})))\n"));
                }
            }
        }
        // Apply explicit denies after every allow, including workspace, authorization and temp paths.
        self.protect_profile(&mut profile, &builtin, access, fixed_write_root.is_some())?;
        let mut denied_paths = strings(policy.get("macos_deny_read_paths"))?;
        denied_paths.extend(DEFAULT_DENY_PATHS.iter().map(|path| (*path).to_owned()));
        for item in denied_paths {
            let path = expand(&item)?;
            for form in std::iter::once(path.clone()).chain(canonical_if_present(&path)?) {
                rule(&mut profile, "deny file-read*", "subpath", &form)?;
            }
        }
        let mut patterns = strings(policy.get("macos_deny_read_regexes"))?;
        patterns.push(DEFAULT_DENY_REGEX.into());
        for pattern in patterns {
            // SBPL regex literals use raw backslashes. Reject anything that could
            // terminate the literal or consume its closing quote.
            if pattern.contains('"') || pattern.ends_with('\\') || pattern.chars().any(char::is_control) {
                return Err(denied("Unsupported sandbox deny expression"));
            }
            profile.push_str(&format!("(deny file-read* (regex #\"{pattern}\"))\n"));
        }
        Ok(profile)
    }
}

#[cfg(target_os = "macos")]
pub(super) struct SeatbeltReadCheck {
    profile: std::ffi::OsString,
    paths: Vec<PathBuf>,
}

#[cfg(target_os = "macos")]
impl SeatbeltReadCheck {
    pub(super) fn from_plan(plan: &Command, cwd: &Path, paths: &[String]) -> io::Result<Option<Self>> {
        if plan.get_program() != "/usr/bin/sandbox-exec" { return Ok(None); }
        let profile = plan.get_args().nth(1).ok_or_else(|| io::Error::other("Missing Seatbelt profile"))?;
        let paths = paths.iter().map(|path| cwd.join(path)).collect();
        Ok(Some(Self { profile: profile.to_owned(), paths }))
    }

    pub(super) fn check(&self) -> io::Result<()> {
        use std::process::Stdio;

        let mut files = Vec::new();
        for path in &self.paths {
            match fs::symlink_metadata(path) {
                Ok(_) => files.push(path),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
        }
        if files.is_empty() { return Ok(()); }
        // Seatbelt applies each file-read* deny to metadata and data access.
        // Use the exact compiled policy to check existing files without reading
        // content or creating anything, including after the command exits.
        let status = Command::new("/usr/bin/sandbox-exec").arg("-p").arg(&self.profile)
            .args(["/usr/bin/stat", "-f", "%HT"]).args(files).env_clear()
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        if !status.success() { return Err(denied("Seatbelt denied access to a modified_files path")); }
        Ok(())
    }
}

#[cfg(windows)]
fn validate_windows_spelling(path: &Path) -> io::Result<()> {
    let canonical = path.canonicalize()?;
    if !path_text(&canonical)?.eq_ignore_ascii_case(path_text(path)?) {
        return Err(denied("modified_files must use the actual Windows file name"));
    }
    Ok(())
}

fn protected_prefix(path: &Path, root: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        let normalize = |path: &Path| path.to_string_lossy().to_lowercase().replace('\\', "/");
        return Path::new(&normalize(path)).starts_with(normalize(root));
    }
    path.starts_with(root)
}

/// Same effective Host UI policy as the authenticated terminal page.
pub(crate) fn terminal_allowed(data: &Path) -> io::Result<bool> {
    let admin = read_object(&data.join("admin_policy.json"))?;
    let mut blocked = false;
    for scope in [&admin["global"], &admin["roles"]["admin"], &admin["invites"][""], &admin["users"]["host"]] {
        if let Some(value) = scope.get("ui_blocks").and_then(|ui| ui.get("block_realtime_terminal")) {
            blocked = value.as_bool().ok_or_else(|| denied("Invalid terminal policy"))?;
        }
    }
    Ok(!blocked)
}

pub(crate) fn blocking_path(data: &Path) -> io::Result<PathBuf> {
    let preferences = data.join("personalization.json");
    let directory = match fs::symlink_metadata(&preferences) {
        Ok(info) if info.is_symlink() => preferences.canonicalize()?.parent()
            .ok_or_else(|| denied("Invalid personalization directory"))?.to_owned(),
        Ok(_) => data.to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => data.to_owned(),
        Err(error) => return Err(error),
    };
    Ok(directory.join("command_blocking.json"))
}

pub(crate) fn blocking_config(data: &Path) -> io::Result<Value> {
    let patch = blocking_patch(&read_object(&blocking_path(data)?)?)?;
    let mut config = serde_json::json!({"enabled":true,"rules":[]});
    config.as_object_mut().unwrap().extend(patch);
    Ok(config)
}

pub(crate) fn blocking_patch(value: &Value) -> io::Result<serde_json::Map<String, Value>> {
    let fields = value.as_object().ok_or_else(|| denied("Invalid command blocking configuration"))?;
    let mut patch = serde_json::Map::new();
    let mut seen = BTreeSet::new();
    for (name, entry) in fields {
        let value = match name.as_str() {
            "enabled" if entry.is_boolean() => entry.clone(),
            "rules" => {
                let rules = entry.as_array().filter(|rules| rules.len() <= 500)
                    .ok_or_else(|| denied("Invalid command blocking rule list"))?;
                let mut clean = Vec::new();
                for rule in rules {
                    let text = rule.as_str().filter(|text| text.chars().count() <= 1000)
                        .ok_or_else(|| denied("Invalid command blocking rule"))?.trim();
                    if text.contains(['\r', '\n']) { return Err(denied("Each command blocking rule must occupy one line")); }
                    if !text.is_empty() && seen.insert(text.to_lowercase()) { clean.push(text); }
                }
                serde_json::json!(clean)
            }
            _ => return Err(denied("Invalid command blocking configuration")),
        };
        patch.insert(name.clone(), value);
    }
    Ok(patch)
}

pub(crate) fn read_object(path: &Path) -> io::Result<Value> {
    match fs::read(path) {
        Ok(bytes) => {
            let value: Value = serde_json::from_slice(&bytes)?;
            if !value.is_object() { return Err(denied("Invalid process policy")); }
            Ok(value)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A broken policy link cannot stand in for a missing configuration.
            match fs::symlink_metadata(path) {
                Err(missing) if missing.kind() == io::ErrorKind::NotFound => Ok(serde_json::json!({})),
                _ => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn strings(value: Option<&Value>) -> io::Result<Vec<String>> {
    let Some(value) = value else { return Ok(Vec::new()); };
    value.as_array().ok_or_else(|| denied("Invalid process policy list"))?.iter().map(|item| {
        item.as_str().map(str::to_owned).ok_or_else(|| denied("Invalid process policy entry"))
    }).filter(|item| item.as_ref().map_or(true, |text| !text.trim().is_empty())).collect()
}

pub(crate) fn expand(path: &str) -> io::Result<PathBuf> {
    let path = path.trim();
    let expanded = if path == "~" || path.starts_with("~/") {
        let home = std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| denied("Trusted home directory unavailable"))?;
        match path.strip_prefix("~/") { Some(rest) => home.join(rest), None => home }
    } else {
        PathBuf::from(path)
    };
    if !expanded.is_absolute() || expanded.parent().is_none()
        || expanded.components().any(|component| component == std::path::Component::ParentDir)
    {
        return Err(denied("Invalid configured process path"));
    }
    Ok(expanded)
}

fn canonical_if_present(path: &Path) -> io::Result<Option<PathBuf>> {
    match path.canonicalize() {
        Ok(path) => Ok(Some(path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn path_text(path: &Path) -> io::Result<&str> {
    path.to_str().ok_or_else(|| denied("Sandbox path is not UTF-8"))
}

fn quote(text: &str) -> io::Result<String> {
    if text.chars().any(char::is_control) { return Err(denied("Invalid sandbox path")); }
    Ok(serde_json::to_string(text)?)
}

fn rule(profile: &mut String, operation: &str, matcher: &str, path: &Path) -> io::Result<()> {
    profile.push_str(&format!("({operation} ({matcher} {}))\n", quote(path_text(path)?)?));
    Ok(())
}

pub(super) fn denied(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

fn platform_applicable(raw: &str) -> bool {
    // A path form that cannot exist on this platform (a Unix absolute path in a
    // Windows configuration, for example) must not disable the whole native
    // file path check.
    if cfg!(windows) { !raw.trim().starts_with("/") } else { true }
}

pub(crate) fn forbidden_path(path: &Path, policy: &Value) -> io::Result<bool> {
    use crate::project_git::path_for_git;

    let text = path_for_git(path).to_string_lossy().replace('\\', "/");
    let normalized = text.to_lowercase();
    let mut blocked = strings(policy.get("macos_deny_read_paths"))?;
    blocked.extend(DEFAULT_DENY_PATHS.iter().map(|path| (*path).to_owned()));
    if cfg!(windows) {
        if let Some(paths) = policy.get("windows_deny_read_paths") {
            blocked.extend(strings(Some(paths))?);
        } else {
            blocked.extend(WINDOWS_DENY_PATHS.iter().map(|path| (*path).to_owned()));
        }
        blocked.extend(["SystemRoot", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(|key| std::env::var(key).ok()));
    }
    for raw in blocked {
        if !platform_applicable(&raw) { continue; }
        let root = expand(&raw)?;
        let canonical = match root.canonicalize() {
            Ok(path) => Some(path),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => None,
            Err(error) => return Err(io::Error::other(error)),
        };
        for root in std::iter::once(&root).chain(canonical.as_ref()) {
            let root = path_for_git(root).to_string_lossy().replace('\\', "/").to_lowercase();
            let root = root.trim_end_matches('/');
            if normalized == root || normalized.strip_prefix(root).is_some_and(|tail| tail.starts_with('/')) {
                return Ok(true);
            }
        }
    }
    if let Some(leaf) = normalized.rsplit('/').next()
        && (leaf == ".env" || leaf.starts_with(".env."))
    {
        return Ok(true);
    }
    for regex in strings(policy.get("macos_deny_read_regexes"))? {
        if cfg!(windows) { continue; }
        if regex != DEFAULT_DENY_REGEX && regex_matches(&regex, &text)? { return Ok(true); }
    }
    Ok(false)
}

#[cfg(unix)]
fn regex_matches(pattern: &str, text: &str) -> io::Result<bool> {
    use std::{ffi::CString, mem::MaybeUninit};
    let pattern = CString::new(pattern).map_err(io::Error::other)?;
    let text = CString::new(text).map_err(io::Error::other)?;
    let mut regex = MaybeUninit::<libc::regex_t>::uninit();
    // REG_EXTENDED handles ordinary deployed deny rules, while invalid rules
    // fail closed rather than widening native authorization.
    if unsafe { libc::regcomp(regex.as_mut_ptr(), pattern.as_ptr(), libc::REG_EXTENDED | libc::REG_NOSUB) } != 0 {
        return Err(io::Error::other("Invalid path deny expression"));
    }
    let result = unsafe { libc::regexec(regex.as_ptr(), text.as_ptr(), 0, std::ptr::null_mut(), 0) };
    unsafe { libc::regfree(regex.as_mut_ptr()); }
    match result {
        0 => Ok(true),
        libc::REG_NOMATCH => Ok(false),
        _ => Err(io::Error::other("Path deny expression could not be applied")),
    }
}

#[cfg(not(unix))]
fn regex_matches(_: &str, _: &str) -> io::Result<bool> {
    Err(io::Error::other("Custom path deny expressions require a supported sandbox platform"))
}
