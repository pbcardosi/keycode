//! Reads and writes the files KeyCode itself uses: settings.json and credentials.json.

use crate::provider::{KeySource, Kind, PRESETS, Provider, ProviderForm, canonical_id, preset};
use serde_json::{Map, Value, json};
use std::{fs, io::{ErrorKind, Write}, path::{Path, PathBuf}};

type Object = Map<String, Value>;

/// The same rule as `keycodeHome` in src/util/paths.ts.
pub fn home() -> PathBuf {
    match std::env::var_os("KEYCODE_HOME") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => dirs::home_dir().unwrap_or_else(|| ".".into()).join(".keycode"),
    }
}

pub fn read_object(path: &Path) -> Result<Object, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Object::new()),
        Err(e) => return Err(format!("Couldn't read {name}: {e}")),
    };
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(format!("{name} is not a settings object")),
        Err(e) => Err(format!("{name} is not valid JSON ({e})")),
    }
}

/// Writes a temporary file first, so a failed save can't damage the old one.
pub fn write_object(path: &Path, object: &Object) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() { fs::create_dir_all(dir)?; }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(serde_json::to_string_pretty(object)?.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    };
    write().map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

fn child<'a>(object: &'a mut Object, key: &str) -> Result<&'a mut Object, String> {
    object.entry(key).or_insert_with(|| json!({})).as_object_mut()
        .ok_or_else(|| format!("\"{key}\" has an unexpected shape, so nothing was saved"))
}

fn text(value: Option<&Value>) -> Option<String> {
    value?.as_str().filter(|s| !s.is_empty()).map(Into::into)
}

fn names(value: Option<&Value>) -> Option<Vec<String>> {
    Some(value?.as_array()?.iter().filter_map(|m| m.as_str().map(Into::into)).collect())
}

fn default_model(id: &str, config: Option<&Value>) -> Option<String> {
    text(config.and_then(|c| c.get("defaultModel")))
        .or_else(|| preset(id).map(|p| p.default_model.clone()))
}

pub fn load(home: &Path) -> Result<ProviderForm, String> {
    let settings = read_object(&home.join("settings.json"))?;
    let credentials = read_object(&home.join("credentials.json"))?;
    let none = Object::new();
    let configs = settings.get("providers").and_then(Value::as_object).unwrap_or(&none);
    let wanted = text(settings.get("provider")).map(|id| canonical_id(&id));
    let mut form = ProviderForm::default();

    let custom = configs.iter().filter(|(id, c)| preset(id).is_none() && c.get("kind") != Some(&json!("fake")));
    for id in PRESETS.iter().map(|p| &p.id).chain(custom.map(|(id, _)| id)) {
        let (config, base) = (configs.get(id), preset(id));
        let get = |key: &str| config.and_then(|c| c.get(key));
        let mut models = names(get("models")).or_else(|| base.map(|p| p.models.clone())).unwrap_or_default();
        let active = wanted.as_ref() == Some(id);
        let model = text(settings.get("model")).filter(|_| active).or_else(|| default_model(id, config));
        let selected_model = model.map_or(0, |m| models.iter().position(|x| *x == m).unwrap_or_else(|| {
            models.insert(0, m);
            0
        }));
        let env_name = match get("apiKeyEnv") {
            Some(name) => name.as_str().map(Into::into),
            None => base.and_then(|p| p.api_key_env.clone()),
        };
        let key_source = if text(get("apiKey")).is_some() {
            Some(KeySource::Settings)
        } else if let Some(name) = env_name.filter(|n| std::env::var(n).is_ok_and(|v| !v.is_empty())) {
            Some(KeySource::Env(name))
        } else if text(credentials.get("providers").and_then(|p| p.get(id))).is_some() {
            Some(KeySource::Stored)
        } else {
            text(get("apiKeyHelper")).map(|_| KeySource::Helper)
        };
        if active { form.active = Some(form.providers.len()); }
        let kind = match get("kind").and_then(Value::as_str) {
            Some("anthropic") => Kind::Anthropic,
            Some(_) => Kind::OpenAi,
            None => base.map_or(Kind::OpenAi, |p| p.kind),
        };
        form.providers.push(Provider {
            id: id.clone(), saved_id: Some(id.clone()), kind, base_url: text(get("baseUrl")),
            models, selected_model, key_source, new_key: String::new(),
        });
    }
    Ok(form)
}

/// Changes only what the form changed. Everything else in the files stays as it is.
pub fn save(home: &Path, form: &ProviderForm, before: &ProviderForm) -> Result<(), String> {
    if let Some(problem) = form.bad_names() { return Err(problem); }
    let (settings_path, credentials_path) = (home.join("settings.json"), home.join("credentials.json"));
    let mut settings = read_object(&settings_path)?;
    let mut credentials = read_object(&credentials_path)?;
    let untouched = (settings.clone(), credentials.clone());
    credentials.entry("version").or_insert_with(|| json!(1));
    let keys = child(&mut credentials, "providers")?;
    let configs = child(&mut settings, "providers")?;

    let old = |id: &Option<String>| before.providers.iter().find(|q| id.is_some() && q.saved_id == *id);
    let mut moved = Vec::new();
    for q in &before.providers {
        let now = form.providers.iter().find(|p| p.saved_id == q.saved_id);
        if now.is_none_or(|p| p.id != q.id) {
            moved.push((q.id.clone(), configs.shift_remove(&q.id), keys.shift_remove(&q.id)));
        }
    }
    for p in &form.providers {
        let was = old(&p.saved_id);
        if let Some((_, config, key)) = moved.iter_mut().find(|(id, ..)| Some(id) == p.saved_id.as_ref()) {
            if let Some(config) = config.take() { configs.insert(p.id.clone(), config); }
            if let Some(key) = key.take() { keys.insert(p.id.clone(), key); }
        }
        if !p.new_key.trim().is_empty() { keys.insert(p.id.clone(), json!(p.new_key.trim())); }

        let mut config = match configs.get(&p.id) {
            Some(Value::Object(c)) => c.clone(),
            _ => Object::new(),
        };
        if was.is_none_or(|q| q.models != p.models) {
            // An emptied built-in provider goes back to its built-in models.
            if p.models.is_empty() && p.preset().is_some() {
                config.shift_remove("models");
                config.shift_remove("defaultModel");
            } else {
                config.insert("models".into(), json!(p.models));
            }
        }
        if was.is_none_or(|q| q.base_url != p.base_url) {
            match p.base_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
                Some(url) => { config.insert("baseUrl".into(), json!(url)); }
                None => { config.shift_remove("baseUrl"); }
            }
            if p.preset().is_none() { config.insert("local".into(), json!(p.is_local())); }
        }
        if was.is_none_or(|q| q.kind != p.kind) { config.insert("kind".into(), json!(p.kind.setting())); }
        let current = default_model(&p.id, configs.get(&p.id));
        match p.model() {
            Some(model) if current.as_deref() != Some(model) => { config.insert("defaultModel".into(), json!(model)); }
            None if p.preset().is_none() => { config.shift_remove("defaultModel"); }
            _ => {}
        }
        if config.is_empty() { configs.shift_remove(&p.id); } else { configs.insert(p.id.clone(), config.into()); }
    }
    if configs.is_empty() { settings.shift_remove("providers"); }

    let choice = |f: &ProviderForm| f.active().map(|p| (p.id.clone(), p.model().map(String::from)));
    if choice(form) != choice(before) {
        match form.active() {
            Some(p) => {
                settings.insert("provider".into(), json!(p.id));
                match p.model() {
                    Some(m) => { settings.insert("model".into(), json!(m)); }
                    None => { settings.shift_remove("model"); }
                }
            }
            None => { settings.shift_remove("provider"); settings.shift_remove("model"); }
        }
    }
    let keys_changed = credentials.get("providers") != untouched.1.get("providers").or(Some(&json!({})));
    if keys_changed { write_object(&credentials_path, &credentials)?; }
    if settings != untouched.0 { write_object(&settings_path, &settings)?; }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keycode-desktop-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn index(form: &ProviderForm, id: &str) -> usize {
        form.providers.iter().position(|p| p.id == id).unwrap()
    }

    #[test]
    fn saves_only_what_changed() {
        let home = temp("merge");
        fs::write(home.join("settings.json"), r#"{"theme":"dark","provider":"ollama","model":"mine","hooks":{"a":[]},"providers":{"groq":{"headers":{"x":"y"}}}}"#).unwrap();
        fs::write(home.join("credentials.json"), r#"{"version":1,"providers":{"mistral":"keep-me"}}"#).unwrap();
        let before = load(&home).unwrap();
        assert_eq!(before.active().unwrap().model(), Some("mine"));
        let mut form = before.clone();
        let groq = index(&form, "groq");
        form.select(groq);
        form.add_model(groq, "new-model");
        form.providers[groq].new_key = " test-key ".into();
        save(&home, &form, &before).unwrap();

        let settings = read_object(&home.join("settings.json")).unwrap();
        assert_eq!((&settings["theme"], &settings["provider"], &settings["model"]), (&json!("dark"), &json!("groq"), &json!("new-model")));
        assert_eq!(settings["hooks"], json!({"a": []}));
        assert_eq!(settings["providers"]["groq"]["headers"], json!({"x": "y"}));
        assert_eq!(settings["providers"]["ollama"], json!({"defaultModel": "mine"}));
        assert!(settings["providers"].get("gemini").is_none());
        assert!(!settings.values().any(|v| v.to_string().contains("test-key")));
        let keys = read_object(&home.join("credentials.json")).unwrap();
        assert_eq!(keys["providers"], json!({"mistral": "keep-me", "groq": "test-key"}));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(home.join("credentials.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn custom_provider_can_be_added_renamed_and_removed() {
        let home = temp("custom");
        let before = load(&home).unwrap();
        let mut form = before.clone();
        let i = form.add();
        form.providers[i].base_url = Some("https://llm.example.com/v1".into());
        form.providers[i].new_key = "k".into();
        form.add_model(i, "m1");
        save(&home, &form, &before).unwrap();

        let before = load(&home).unwrap();
        let mut form = before.clone();
        assert_eq!(form.providers[i].key_source, Some(KeySource::Stored));
        form.providers[i].id = "work".into();
        save(&home, &form, &before).unwrap();
        let settings = read_object(&home.join("settings.json")).unwrap();
        assert_eq!(settings["providers"]["work"]["baseUrl"], "https://llm.example.com/v1");
        assert!(settings["providers"].get("custom1").is_none());
        assert_eq!(read_object(&home.join("credentials.json")).unwrap()["providers"], json!({"work": "k"}));

        let before = load(&home).unwrap();
        let mut form = before.clone();
        form.remove(i);
        save(&home, &form, &before).unwrap();
        assert_eq!(read_object(&home.join("credentials.json")).unwrap()["providers"], json!({}));
        assert!(read_object(&home.join("settings.json")).unwrap().get("providers").is_none());
    }

    #[test]
    fn emptying_a_built_in_provider_restores_its_models() {
        let home = temp("emptied");
        let before = load(&home).unwrap();
        let mut form = before.clone();
        let i = index(&form, "groq");
        form.add_model(i, "extra");
        save(&home, &form, &before).unwrap();
        let before = load(&home).unwrap();
        let mut form = before.clone();
        while !form.providers[i].models.is_empty() { form.remove_model(i); }
        save(&home, &form, &before).unwrap();
        assert_eq!(load(&home).unwrap().providers[i].models, preset("groq").unwrap().models);
        assert!(read_object(&home.join("settings.json")).unwrap().get("providers").is_none());
    }

    #[test]
    fn broken_settings_are_never_overwritten() {
        let home = temp("broken");
        fs::write(home.join("settings.json"), "{nope").unwrap();
        assert!(load(&home).is_err());
        let mut form = ProviderForm::default();
        form.add();
        assert!(save(&home, &form, &ProviderForm::default()).is_err());
        assert_eq!(fs::read_to_string(home.join("settings.json")).unwrap(), "{nope");
        assert!(!home.join("credentials.json").exists());
    }

    #[test]
    fn names_must_be_free_and_valid() {
        let home = temp("names");
        let before = load(&home).unwrap();
        let mut form = before.clone();
        let i = form.add();
        for bad in ["", "My LLM", "groq", "google", "fake"] {
            form.providers[i].id = bad.into();
            assert!(save(&home, &form, &before).is_err(), "{bad}");
        }
    }
}
