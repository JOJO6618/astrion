pub(crate) use super::view::command::{Git, NULL_DEVICE, object_id};
use super::{GitResult, discovery::Repository};

impl Repository {
    pub(super) fn git(&self) -> Git {
        // Bind object queries to the validated metadata and omit working-tree
        // and index state, including uncommitted attributes.
        Git::new(&self.path).bare(&self.git_dir)
    }
}

pub(super) fn commit_sha(repo: &Repository, reference: &str) -> GitResult<String> {
    if reference.is_empty()
        || reference.chars().count() > 512
        || reference.starts_with('-')
        || reference.contains(['\0', '\r', '\n'])
    {
        return Err("无效的提交或分支。".into());
    }
    let expression = format!("{reference}^{{commit}}");
    object_id(
        repo.git()
            .read(["rev-parse", "--verify", "--end-of-options", &expression])?,
    )
}
