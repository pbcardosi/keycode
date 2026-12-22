//! Providers as the form edits them, on top of KeyCode's built-in presets.

use serde::Deserialize;
use std::{fmt, sync::LazyLock};
use tungstenite::http::Uri;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub display_name: String,
    pub kind: Kind,
    pub base_url: String,
    pub api_key_env: Option<String>,
    pub default_model: String,
    pub models: Vec<String>,
    pub local: bool,
}

/// Generated from src/providers/presets.ts by scripts/desktop-presets.mjs. T-P4 checks they agree.
pub static PRESETS: LazyLock<Vec<Preset>> =
    LazyLock::new(|| {
        let mut presets: Vec<Preset> = serde_json::from_str(include_str!("../presets.json")).expect("presets.json is valid");
        presets.sort_by_key(|p| !p.local); // the ones that need no key come first
        presets
    });

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// The same aliases as `canonicalProviderId` in src/providers/registry.ts.
pub fn canonical_id(id: &str) -> String {
    let id = id.to_lowercase();
    match id.as_str() {
        "google" | "google-gemini" => "gemini".into(),
        "lm-studio" | "lm_studio" => "lmstudio".into(),
        "llama.cpp" | "llama_cpp" => "llamacpp".into(),
        "github-models" | "github_models" => "github".into(),
        _ => id,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub enum Kind {
    #[serde(rename = "openai-compatible")]
    OpenAi,
    #[serde(rename = "anthropic")]
    Anthropic,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::OpenAi, Self::Anthropic];
    pub fn setting(self) -> &'static str {
        match self { Self::OpenAi => "openai-compatible", Self::Anthropic => "anthropic" }
    }
    pub fn label(self) -> &'static str {
        match self { Self::OpenAi => "OpenAI compatible", Self::Anthropic => "Anthropic" }
    }
}

/// Where KeyCode will find the key, in the order it looks.
#[derive(Clone, Debug, PartialEq)]
pub enum KeySource { Settings, Env(String), Stored, Helper }

#[derive(Clone)]
pub struct Provider {
    pub id: String,
    /// The id on disk; `None` until a new provider is saved.
    pub saved_id: Option<String>,
    pub kind: Kind,
    pub base_url: Option<String>,
    pub models: Vec<String>,
    pub selected_model: usize,
    pub key_source: Option<KeySource>,
    /// A key typed into the form and not saved yet.
    pub new_key: String,
}

impl Provider {
    pub fn preset(&self) -> Option<&'static Preset> {
        preset(self.saved_id.as_deref()?)
    }

    pub fn url(&self) -> &str {
        match self.base_url.as_deref() {
            Some(url) => url,
            None => self.preset().map_or("", |p| &p.base_url),
        }
    }

    /// KeyCode's own rule: only a local preset or a loopback address runs without a key.
    pub fn is_local(&self) -> bool {
        self.preset().map_or_else(|| is_loopback(self.url()), |p| p.local)
    }

    pub fn has_key(&self) -> bool {
        self.key_source.is_some() || !self.new_key.trim().is_empty()
    }

    pub fn model(&self) -> Option<&str> {
        self.models.get(self.selected_model).map(String::as_str)
    }

    pub fn problems(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if !is_web_url(self.url()) {
            errs.push(format!("{}: the endpoint must start with http:// or https://", self.id));
        } else if !self.is_local() && !self.has_key() {
            errs.push(format!("{}: needs an API key", self.id));
        }
        if self.model().is_none() {
            errs.push(format!("{}: add a model", self.id));
        }
        errs
    }
}

/// Hand-written so that printing a provider never prints its key.
impl fmt::Debug for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Provider").field("id", &self.id).field("models", &self.models)
            .field("key_source", &self.key_source).finish_non_exhaustive()
    }
}

fn is_web_url(url: &str) -> bool {
    url.trim().parse::<Uri>().is_ok_and(|u| matches!(u.scheme_str(), Some("http" | "https")) && u.host().is_some())
}

fn is_loopback(url: &str) -> bool {
    url.trim().parse::<Uri>().ok().and_then(|u| u.host().map(str::to_lowercase))
        .is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

#[derive(Clone, Debug, Default)]
pub struct ProviderForm {
    pub providers: Vec<Provider>,
    pub active: Option<usize>,
    pub dirty: bool,
}

impl ProviderForm {
    pub fn active(&self) -> Option<&Provider> {
        self.providers.get(self.active?)
    }

    /// What stops the active provider from running. Empty means ready.
    pub fn validate(&self) -> Vec<String> {
        self.active().map_or_else(
            || vec!["No provider chosen. Pick one and press Use this provider.".into()],
            Provider::problems,
        )
    }

    /// Names KeyCode could not store. These block saving.
    pub fn bad_names(&self) -> Option<String> {
        for (i, p) in self.providers.iter().enumerate() {
            let mut chars = p.id.chars();
            let ok = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
            if !ok {
                return Some(format!("\"{}\": names use a-z, 0-9, - and _, starting with a letter or digit", p.id));
            }
            let reserved = p.preset().is_none() && (p.id == "fake" || preset(&canonical_id(&p.id)).is_some());
            if reserved || self.providers[..i].iter().any(|q| q.id == p.id) {
                return Some(format!("\"{}\" is already taken", p.id));
            }
        }
        None
    }

    pub fn select(&mut self, i: usize) {
        if i < self.providers.len() && self.active != Some(i) { self.active = Some(i); self.dirty = true; }
    }

    pub fn cycle_model(&mut self, i: usize, delta: isize) {
        if let Some(p) = self.providers.get_mut(i) && p.models.len() > 1 {
            p.selected_model = (p.selected_model as isize + delta).rem_euclid(p.models.len() as isize) as usize;
            self.dirty = true;
        }
    }

    pub fn add(&mut self) -> usize {
        let id = (1..).map(|n| format!("custom{n}")).find(|id| self.providers.iter().all(|p| &p.id != id)).unwrap();
        self.providers.push(Provider {
            id, saved_id: None, kind: Kind::OpenAi, base_url: None, models: vec![],
            selected_model: 0, key_source: None, new_key: String::new(),
        });
        self.dirty = true;
        self.providers.len() - 1
    }

    pub fn remove(&mut self, i: usize) {
        if i >= self.providers.len() { return; }
        self.providers.remove(i);
        self.active = match self.active {
            Some(a) if a == i => None,
            Some(a) if a > i => Some(a - 1),
            a => a,
        };
        self.dirty = true;
    }

    pub fn add_model(&mut self, i: usize, name: &str) {
        let name = name.trim();
        if let Some(p) = self.providers.get_mut(i) && !name.is_empty() {
            p.selected_model = p.models.iter().position(|m| m == name).unwrap_or_else(|| {
                p.models.push(name.into());
                p.models.len() - 1
            });
            self.dirty = true;
        }
    }

    pub fn remove_model(&mut self, i: usize) {
        if let Some(p) = self.providers.get_mut(i) && p.selected_model < p.models.len() {
            p.models.remove(p.selected_model);
            p.selected_model = p.selected_model.min(p.models.len().saturating_sub(1));
            self.dirty = true;
        }
    }
}
