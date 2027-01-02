//! Servers, models and how the agent is set.
use std::collections::BTreeMap;

use crate::{Mode, Text};

wire! {
    pub struct Config {
        /// the model of a new chat: `alias:ID` or `SERVER/MODEL`
        pub model: Text,
        pub image: Text,
        pub look: Text,
        pub stars: Vec<Text>,
        pub aliases: Vec<Alias>,
        pub providers: Vec<Provider>,
        pub xvii: Xvii,
        pub agent: Agent,
    }
    pub struct Alias {
        pub id: Text,
        pub name: Text,
        pub model: Text,
    }
    pub struct Provider {
        pub id: Text,
        pub name: Text,
        /// `anthropic` or `openai`
        #[serde(rename = "type")]
        pub kind: Text,
        pub url: Text,
        pub models: Vec<Model>,
        /// there is a key; it is never told
        pub keyed: bool,
        /// the key is of this session
        pub session: bool,
        /// the variable that should hold the key and does not
        pub missing: Text,
        pub off: Text,
        pub fetched: Option<u64>,
    }
    pub struct Model {
        pub id: Text,
        pub name: Text,
        pub most: Option<u64>,
        pub own: bool,
    }
    /// The servers of the xvii cloud, when its tool is signed in.
    pub struct Xvii {
        /// why not; nobody knows yet when it is not said
        pub off: Option<Text>,
        pub why: Text,
        pub dropped: bool,
    }
    pub struct Agent {
        pub compact: Text,
        pub limits: Limits,
        pub web: Web,
        pub workers: Workers,
        pub fence: Fence,
        pub hooks: Vec<crate::Hook>,
        pub effort: Efforts,
        pub profiles: Vec<crate::Profile>,
        pub cache: Option<bool>,
        /// the models that were asked together last
        pub race: Vec<Text>,
        pub notify: Option<bool>,
        /// no step is asked for
        pub skip: bool,
        /// how the project of a chat follows its work: `ask`, `auto` or `off`
        pub follow: Text,
        pub screens: crate::Screens,
        #[serde(rename = "memoryBytes")]
        pub memory_bytes: Option<u64>,
    }
    /// How far an answer may go. `None` is no limit.
    pub struct Limits {
        pub steps: Option<u64>,
        pub minutes: Option<u64>,
        pub tokens: Option<u64>,
    }
    pub struct Web {
        pub on: Option<bool>,
        /// `auto` or `searx`
        pub search: Text,
        pub searx: Text,
    }
    pub struct Workers {
        pub on: Option<bool>,
        /// `auto`, `ask` or `off`
        pub mode: Text,
        pub parallel: Option<u64>,
        pub share: Option<u64>,
        pub isolate: bool,
        pub model: Text,
        pub steps: Option<u64>,
        pub minutes: Option<u64>,
        pub roles: BTreeMap<String, Text>,
    }
    pub struct Fence {
        pub on: Option<bool>,
        pub net: Option<bool>,
        pub also: Vec<Opening>,
    }
    /// A folder beside the project that commands may see.
    pub struct Opening {
        pub path: Text,
        pub write: bool,
    }
    pub struct Efforts {
        pub global: Text,
        pub routes: BTreeMap<String, Text>,
        pub roles: BTreeMap<String, Text>,
    }
}
impl Config {
    pub fn server(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| &*p.id == id)
    }
    pub fn alias(&self, model: &str) -> Option<&Alias> {
        let id = model.strip_prefix("alias:")?;
        self.aliases.iter().find(|a| &*a.id == id)
    }
    /// `SERVER/MODEL` behind an alias, or what was given.
    pub fn target<'a>(&'a self, model: &'a str) -> &'a str {
        if model.starts_with("alias:") {
            self.alias(model).map_or("", |a| &a.model)
        } else {
            model
        }
    }
    /// The server and the name of a model, both as their ids.
    pub fn route<'a>(&'a self, model: &'a str) -> Option<(&'a str, &'a str)> {
        self.target(model).split_once('/')
    }
}
/// The mode of a profile may be left out.
pub(crate) type Way = Option<Mode>;
