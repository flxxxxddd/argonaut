//! The repository of a project: what has changed in it, and what was said after a step.
use crate::Text;

wire! {
    pub struct Git {
        pub chat: Text,
        pub project: Text,
        /// `work`: not committed yet. `branch`: new in it. `chat`: written by the agent there, also without a repository.
        pub against: Text,
        /// there is no repository
        pub none: bool,
        pub problem: Text,
        pub root: Text,
        /// where in it the project is, with a `/` at its end
        pub prefix: Text,
        /// empty when a commit is looked at, and no branch
        pub branch: Text,
        /// it has a commit
        pub born: bool,
        pub upstream: Text,
        pub ahead: u64,
        pub behind: u64,
        /// what the branch is merged into
        pub base: Text,
        /// so many files are not committed
        pub waiting: u64,
        pub files: Vec<Changed>,
        pub log: Vec<Commit>,
        pub branches: Vec<Branch>,
        /// `merge`, `rebase` or `cherry-pick` that is not done
        pub doing: Text,
        /// there is a server
        pub remote: bool,
        pub host: Text,
        pub repo: Text,
    }
    pub struct Commit {
        pub id: Text,
        pub title: Text,
        pub at: u64,
        pub who: Text,
        pub pushed: bool,
    }
    pub struct Branch {
        pub name: Text,
        pub at: u64,
        pub upstream: Text,
    }
    pub struct GitDiff {
        pub chat: Text,
        pub project: Text,
        pub against: Text,
        pub path: Text,
        pub whole: bool,
        pub diff: Text,
        pub binary: bool,
        pub problem: Text,
    }
    pub struct GitSaid {
        pub chat: Text,
        pub project: Text,
        pub act: Text,
        pub request: bool,
        pub ok: bool,
        pub text: Text,
        pub url: Text,
    }
}
/// A file that is not as it was. It goes back to the engine as it came, and is committed only if it still is so.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Changed {
    pub path: Text,
    /// its name before
    #[serde(skip_serializing_if = "str::is_empty")]
    pub from: Text,
    /// `new`, `gone`, `moved`, `changed` or `clash`
    pub state: Text,
    #[serde(skip_serializing)]
    pub staged: bool,
    pub added: u64,
    pub removed: u64,
    #[serde(skip_serializing)]
    pub binary: bool,
    /// it looks like one with keys in it
    #[serde(skip_serializing)]
    pub secret: bool,
    pub seal: Text,
}
