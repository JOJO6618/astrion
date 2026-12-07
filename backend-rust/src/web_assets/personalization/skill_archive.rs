//! Validate a workspace skill before archiving it to the private Host library.
use std::{io, path::Path};

use cap_fs_ext::DirExt;
use serde_json::{Value, json};

use super::Personalization;
use crate::knowledge::storage::{ensure_dir, open_canonical_dir};
pub(super) use crate::tools::skill_archive::{copy_atomic, inspect_tree};

pub(crate) const CREATE_SKILL: &str = "create_skill";

pub(crate) fn create_skill_definition() -> Value {
    json!({"type":"function","function":{"name":CREATE_SKILL,
        "description":"验证技能目录中的 SKILL.md，并归档到个人技能库。目录名以英文字母或数字开头，可包含下划线和连字符。",
        "parameters":{"type":"object","properties":{"source_dir":{"type":"string"},"intent":{"type":"string"}},
            "required":["source_dir"]}}})
}

impl Personalization {
    pub(crate) fn create_workspace_skill(
        &self,
        workspace: &Path,
        root: &Path,
        source: &str,
    ) -> io::Result<Value> {
        let prefs = &self.preferences;
        let mut prepared = prefs
            .updates
            .lock()
            .map_err(|_| io::Error::other("Skill archive is unavailable"))?;
        let data = prefs.catalog.host_data_dir();
        let id = crate::tools::skill_archive::archive(root, data, source, &prefs.private_skills)?;
        // A newly archived library entry must reach other workspaces on their
        // next use, not only the current workspace copy.
        prepared.clear();
        let mut result =
            json!({"success":true,"skill_name":id,"summary":format!("已归档技能 {id}。")});
        let mirrored = (|| -> io::Result<()> {
            if self.workspace_skill_mirror {
                let config = super::Store::open(data)?.read(&prefs.catalog.load())?;
                let catalog = super::skills_catalog(&prefs.global_skills, &prefs.private_skills);
                let (selected, _) = super::skill_selection(&config, &catalog);
                let enabled = selected.into_iter().map(str::to_owned).collect::<Vec<_>>();
                let record = prefs.mirror(workspace, enabled, &catalog, &config)?;
                prepared.insert(workspace.to_owned(), record);
                return Ok(());
            }
            let root = open_canonical_dir(workspace)?;
            let target = ensure_dir(&ensure_dir(&root, ".astrion")?, "skills")?;
            let source = open_canonical_dir(&prefs.private_skills)?.open_dir_nofollow(&id)?;
            copy_atomic(&source, &target, &id, &|_| Ok(()))
        })();
        if mirrored.is_err() {
            result["sync_warning"] = json!("技能已归档，当前工作区副本无法刷新。");
        }
        Ok(result)
    }
}
