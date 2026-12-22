use crate::{error::Result, git, repo::Repo};
use gix_index::hash::Kind;
use std::path::{Path, PathBuf};

const LISTING_SETTINGS: &str =
    r"^(core\.(ignorecase|precomposeunicode|excludesfile)|extensions\.objectformat)$";
const KEY_END: char = '\n';
const IMPLIED_VALUE: &str = "true";
const ENABLED_VALUES: [&str; 4] = ["true", "yes", "on", "1"];
const SHA256_FORMAT: &str = "sha256";

#[derive(Debug, Clone)]
pub struct ListingRules {
    pub ignore_case: bool,
    pub precompose_unicode: bool,
    pub excludes_file: Option<PathBuf>,
    pub object_hash: Kind,
}

impl ListingRules {
    pub async fn read(repo: &Repo) -> Result<Self> {
        let settings = git::run(
            &repo.root,
            &[
                "config",
                "-z",
                "--type=path",
                "--get-regexp",
                LISTING_SETTINGS,
            ],
            None,
        )
        .await?
        .accept(&git::SUCCESS_OR_DIFFERENT)?
        .text();
        let defaults = Self {
            ignore_case: false,
            precompose_unicode: false,
            excludes_file: default_excludes_file(),
            object_hash: Kind::Sha1,
        };
        Ok(git::nul_fields(&settings).fold(defaults, |rules, setting| {
            rules.with_setting(&repo.root, setting)
        }))
    }

    fn with_setting(self, root: &Path, setting: &str) -> Self {
        let (key, value) = setting
            .split_once(KEY_END)
            .unwrap_or((setting, IMPLIED_VALUE));
        match key {
            "core.ignorecase" => Self {
                ignore_case: is_enabled(value),
                ..self
            },
            "core.precomposeunicode" => Self {
                precompose_unicode: is_enabled(value),
                ..self
            },
            "core.excludesfile" => Self {
                excludes_file: configured_file(root, value),
                ..self
            },
            "extensions.objectformat" => Self {
                object_hash: hash_kind(value),
                ..self
            },
            _ => self,
        }
    }
}

fn is_enabled(value: &str) -> bool {
    ENABLED_VALUES
        .iter()
        .any(|enabled| value.eq_ignore_ascii_case(enabled))
}

fn configured_file(root: &Path, value: &str) -> Option<PathBuf> {
    (!value.is_empty()).then(|| root.join(value))
}

fn hash_kind(format: &str) -> Kind {
    if format.eq_ignore_ascii_case(SHA256_FORMAT) {
        return Kind::Sha256;
    }
    Kind::Sha1
}

#[cfg(feature = "test-utils")]
fn default_excludes_file() -> Option<PathBuf> {
    None
}

#[cfg(not(feature = "test-utils"))]
fn default_excludes_file() -> Option<PathBuf> {
    let configured = std::env::var_os("XDG_CONFIG_HOME").filter(|folder| !folder.is_empty());
    let settings = configured
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".config")))?;
    Some(settings.join("git").join("ignore"))
}
