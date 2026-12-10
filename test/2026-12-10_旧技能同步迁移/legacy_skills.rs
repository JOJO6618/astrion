use super::*;
use std::{fs, path::PathBuf};

const SCHEDULED: &str = "scheduled-tasks";
const LEGACY: &str = include_str!("scheduled-tasks-before-asta.md");
const CURRENT: &str = include_str!("../../agentskills/scheduled-tasks/SKILL.md");

struct Fixture {
    root: PathBuf,
    global: PathBuf,
    private: PathBuf,
    data: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test/2026-12-10_旧技能同步迁移")
            .join(format!("run-{}", Uuid::new_v4()));
        let global = root.join("global");
        let private = root.join("private");
        let data = root.join("data");
        for dir in [&global, &private, &data] {
            fs::create_dir_all(dir).unwrap();
        }
        Self {
            root,
            global,
            private,
            data,
        }
    }

    fn workspace(&self, name: &str) -> PathBuf {
        let root = self.root.join(name);
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    fn sync(&self, workspace: &Path, selected: &[String]) -> Manifest {
        let catalog = super::super::metadata::skills_catalog(&self.global, &self.private);
        sync(
            workspace,
            &self.data,
            &self.global,
            &self.private,
            selected,
            &catalog,
            true,
        )
        .unwrap();
        let name = format!("{}.json", sha256(workspace.as_os_str().as_encoded_bytes()));
        match fs::read(self.data.join("workspace_skill_mirrors").join(name)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
            Err(error) if error.kind() == ErrorKind::NotFound => Manifest::new(),
            Err(error) => panic!("Could not read workspace skill manifest: {error}"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_skill(root: &Path, id: &str, text: &str) -> PathBuf {
    let folder = root.join(id);
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("SKILL.md");
    fs::write(&file, text).unwrap();
    file
}

#[test]
fn legacy_builtin_mirror_updates_and_stays_managed() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace("legacy");
    let local = write_skill(&workspace.join(".astrion/skills"), SCHEDULED, LEGACY);
    let source = write_skill(&fixture.global, SCHEDULED, CURRENT);
    let selected = [SCHEDULED.to_owned()];

    assert!(fixture.sync(&workspace, &[]).is_empty());
    assert_eq!(fs::read_to_string(&local).unwrap(), LEGACY);

    let manifest = fixture.sync(&workspace, &selected);
    assert!(manifest.contains_key(SCHEDULED));
    assert_eq!(fs::read_to_string(&local).unwrap(), CURRENT);

    let updated = format!("{CURRENT}\nPackaged revision after migration.\n");
    fs::write(source, &updated).unwrap();
    let next = fixture.sync(&workspace, &selected);
    assert_ne!(next[SCHEDULED], manifest[SCHEDULED]);
    assert_eq!(fs::read_to_string(&local).unwrap(), updated);
}

#[test]
fn exact_private_copy_is_adopted_and_edited_or_project_copies_are_preserved() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace("preserve");
    let root = workspace.join(".astrion/skills");
    let local_legacy = write_skill(&root, SCHEDULED, LEGACY);
    let local_extra = local_legacy.with_file_name("local-notes.md");
    fs::write(&local_extra, "Keep local notes").unwrap();
    write_skill(&fixture.global, SCHEDULED, CURRENT);

    let private_id = "personal-check";
    let original = "---\nname: personal-check\ndescription: Private skill\n---\nPrivate body\n";
    let source = write_skill(&fixture.private, private_id, original);
    let local_private = write_skill(&root, private_id, original);
    let selected = [SCHEDULED.to_owned(), private_id.to_owned()];
    let manifest = fixture.sync(&workspace, &selected);
    assert_eq!(
        manifest.keys().map(String::as_str).collect::<Vec<_>>(),
        [private_id]
    );
    assert_eq!(fs::read_to_string(&local_legacy).unwrap(), LEGACY);
    assert_eq!(
        fs::read_to_string(&local_extra).unwrap(),
        "Keep local notes"
    );

    let updated = format!("{original}Updated private copy.\n");
    fs::write(source, &updated).unwrap();
    let next = fixture.sync(&workspace, &selected);
    assert_ne!(manifest[private_id], next[private_id]);
    assert_eq!(fs::read_to_string(&local_private).unwrap(), updated);

    fs::remove_file(local_extra).unwrap();
    let project = write_skill(
        &workspace.join(".agents/skills"),
        SCHEDULED,
        "Project skill",
    );
    let next = fixture.sync(&workspace, &selected);
    assert!(!next.contains_key(SCHEDULED));
    assert_eq!(fs::read_to_string(project).unwrap(), "Project skill");
    assert_eq!(fs::read_to_string(local_legacy).unwrap(), LEGACY);
}
