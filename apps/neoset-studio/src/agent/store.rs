//! What NeoAgent remembers between runs, on this computer only. The key is never among it: that is
//! kept by the system's password store.

use neoagent::connect::{Connection, Offer, Provider};
use neoagent::cost::{self, Ledger, Price};
use serde::{Deserialize, Serialize};

use crate::prefs::{self, Home};

/// Most notes on a person's taste.
const TASTES: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Store {
    /// The service in use, once a key was accepted.
    pub provider: Option<Provider>,
    pub model: String,
    /// The address of a service that is neither Claude nor Gemini.
    pub url: String,
    /// The models the key could use when it was checked.
    pub offers: Vec<Offer>,
    pub ledger: Ledger,
    /// Speaks up by itself now and then.
    pub suggests: bool,
    /// Photos may be sent without asking each time.
    pub photos: bool,
    /// What was learned about the person's taste.
    pub taste: Vec<String>,
}

impl Store {
    pub fn load(home: &Home) -> Self {
        home.agent().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, home: &Home) -> Result<(), String> {
        let Some(path) = home.agent() else { return Ok(()) };
        prefs::write(&path, &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }

    /// The connection as it is kept: without the key.
    pub fn connection(&self) -> Option<Connection> {
        let provider = self.provider?;
        Some(Connection {
            provider,
            key: String::new(),
            model: self.model.clone(),
            url: (provider == Provider::Other).then(|| self.url.clone()),
        })
    }

    /// What the model costs; for an unknown one, as much as the dearer ones.
    pub fn price(&self) -> Price {
        self.known_price().unwrap_or(cost::UNKNOWN)
    }

    pub fn known_price(&self) -> Option<Price> {
        cost::price_of(&self.model)
    }

    /// The model's name for people.
    pub fn model_name(&self) -> &str {
        self.offers.iter().find(|o| o.id == self.model).map_or(&self.model, |o| &o.name)
    }

    pub fn learn(&mut self, note: String) {
        if self.taste.iter().any(|t| t.eq_ignore_ascii_case(&note)) {
            return;
        }
        self.taste.push(note);
        if self.taste.len() > TASTES {
            self.taste.remove(0);
        }
    }

    pub fn spent(&self) -> f64 {
        self.ledger.spent(&this_month())
    }

    pub fn left(&self) -> Option<f64> {
        self.ledger.left(&this_month())
    }

    /// What a request has cost on average, or a rough guess before there were any.
    pub fn per_request(&self) -> (f64, bool) {
        let month = this_month();
        match self.ledger.requests.get(&month) {
            Some(n) if *n >= 3 => (self.ledger.spent(&month) / f64::from(*n), true),
            _ => (self.price().of(TYPICAL), false),
        }
    }
}

/// What three directions are reckoned to take, with the menu of effects read once and then kept.
const TYPICAL: cost::Usage = cost::Usage { input: 9_000, kept: 20_000, reread: 90_000, output: 5_000 };

pub fn this_month() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    cost::month(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_without_the_key_and_read_back() {
        let dir = std::env::temp_dir().join(format!("neoset-agent-{}", std::process::id()));
        let home = Home::Folder(dir.clone());
        let mut s = Store { provider: Some(Provider::Gemini), model: "gemini-4-carbon".into(), ..Store::default() };
        s.learn("Likes grain".into());
        s.learn("likes grain".into());
        s.ledger.add("2026-12", 0.5);
        s.save(&home).expect("save");
        let text = std::fs::read_to_string(home.agent().expect("place")).expect("file");
        assert!(!text.to_lowercase().contains("key"), "{text}");
        assert_eq!(Store::load(&home), s);
        assert_eq!(s.taste.len(), 1);
        assert_eq!(s.connection().map(|c| (c.model, c.key)), Some(("gemini-4-carbon".into(), String::new())));
        let _ = std::fs::remove_dir_all(dir);
    }
}
