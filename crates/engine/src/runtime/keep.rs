//! The questions that are kept: a window gets them when it looks for them, and all windows when one was changed.
use super::*;
use crate::recipes;

impl Owner {
    pub(super) fn recipes(&mut self, c: &V) -> io::Result<()> {
        let config = self.paths.config.clone();
        let (mut problem, mut saved) = (String::new(), String::new());
        match s(&c["act"]) {
            "save" => match recipes::save(&config, s(&c["was"]), c) {
                Ok(name) => saved = name,
                Err(why) => problem = why,
            },
            "drop" => {
                if let Err(why) = recipes::drop(&config, s(&c["name"])) {
                    problem = why
                }
            }
            _ => {}
        }
        let root = self.root(c);
        let rows = recipes::all(&config, &self.paths.home, root.as_deref());
        emit(
            json!({"recipes":{"project":s(&c["project"]),"rows":rows,"problem":problem,"saved":saved}}),
        )
    }
}
