//! The account's organizations. The service shows one at a time, and each has its own cache file.
//! `orgs.json` in the data folder remembers the list and the choice.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = "orgs.json";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Org {
    pub id: String,
    pub name: String,
    pub home: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Orgs {
    /// The chosen organization other than the home one.
    active: Option<String>,
    pub list: Vec<Org>,
}

impl Orgs {
    pub fn load(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        std::fs::write(folder.join(FILE), serde_json::to_vec(self)?).context("cannot save the organization list")
    }

    /// The id to sign in to, `None` for the home organization.
    pub fn guest(&self) -> Option<&str> {
        // The id becomes part of a file name.
        self.active.as_deref().filter(|id| id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
    }

    pub fn database(&self) -> String {
        self.guest().map_or_else(|| "teams.db".into(), |id| format!("teams-{id}.db"))
    }

    pub fn switch(&mut self, id: &str) -> Result<()> {
        let org = self.list.iter().find(|org| org.id == id).context("unknown organization")?;
        self.active = (!org.home).then(|| org.id.clone());
        Ok(())
    }

    pub fn listing(&self) -> Value {
        let active = self.guest();
        self.list
            .iter()
            .map(|org| json!({ "id": org.id, "name": org.name, "active": active.map_or(org.home, |id| id == org.id) }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn org(id: &str, home: bool) -> Org {
        Org { id: id.into(), name: id.into(), home }
    }

    #[test]
    fn switching_selects_a_cache_of_its_own_and_home_keeps_the_first_one() {
        let mut orgs = Orgs { active: None, list: vec![org("aa-1", true), org("bb-2", false)] };
        assert_eq!(orgs.database(), "teams.db");
        orgs.switch("bb-2").unwrap();
        assert_eq!(orgs.database(), "teams-bb-2.db");
        assert_eq!(orgs.listing()[1]["active"], json!(true));
        orgs.switch("aa-1").unwrap();
        assert_eq!(orgs.database(), "teams.db");
        assert!(orgs.switch("cc-3").is_err());
    }

    #[test]
    fn an_id_that_is_not_a_tenant_id_never_reaches_a_file_name() {
        let orgs = Orgs { active: Some(r"..\evil".into()), list: Vec::new() };
        assert_eq!(orgs.database(), "teams.db");
    }
}
