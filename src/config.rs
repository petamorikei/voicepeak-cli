use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::voicepeak::{Voice, VoiceParams};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmotionParam {
    pub name: String,
    pub value: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoicePreset {
    pub name: String,
    pub narrator: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emotions: Vec<EmotionParam>,
    #[serde(flatten)]
    pub params: VoiceParams,
}

impl VoicePreset {
    pub fn get_emotion_string(&self) -> String {
        self.emotions
            .iter()
            .map(|e| format!("{}={}", e.name, e.value))
            .collect::<Vec<_>>()
            .join(",")
    }
}

impl EmotionParam {
    pub fn new(name: &str, value: i32) -> Self {
        Self {
            name: name.to_string(),
            value,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_preset: Option<String>,
    #[serde(default)]
    pub presets: Vec<VoicePreset>,
}

/// Voice settings given on the command line.
#[derive(Debug, Default)]
pub struct VoiceOverrides {
    pub preset: Option<String>,
    pub narrator: Option<String>,
    pub emotion: Option<String>,
    pub params: VoiceParams,
}

pub fn get_config_path() -> Result<PathBuf> {
    let home_dir = dirs::home_dir().context("Could not find home directory")?;
    let config_dir = home_dir.join(".config").join("vpsay");

    if !config_dir.exists() {
        fs::create_dir_all(&config_dir)?;
    }

    Ok(config_dir.join("config.toml"))
}

pub fn load_config() -> Result<Config> {
    let config_path = get_config_path()?;

    if !config_path.exists() {
        let default_config = Config::default();
        save_config(&default_config)?;
        return Ok(default_config);
    }

    let content = fs::read_to_string(&config_path)?;
    toml::from_str(&content).with_context(|| format!("Failed to parse {}", config_path.display()))
}

pub fn save_config(config: &Config) -> Result<()> {
    let config_path = get_config_path()?;
    let content = toml::to_string_pretty(config)?;
    fs::write(&config_path, content)?;
    Ok(())
}

impl Config {
    fn find_preset(&self, name: &str) -> Option<&VoicePreset> {
        self.presets.iter().find(|preset| preset.name == name)
    }

    /// Resolves the voice and parameters with the precedence: CLI > preset > VOICEPEAK defaults.
    /// The preset is the one given by `-p`, or `default_preset` when `-p` is omitted. Each field is
    /// overridden on its own; `-e` replaces the preset's emotions as a whole.
    pub fn resolve_voice(&self, overrides: &VoiceOverrides) -> Result<Voice> {
        let preset = match &overrides.preset {
            Some(name) => Some(self.find_preset(name).with_context(|| {
                format!("Unknown preset: {name}. Use --list-presets to see available presets.")
            })?),
            None => match &self.default_preset {
                Some(name) => {
                    let preset = self.find_preset(name);
                    if preset.is_none() {
                        eprintln!("Warning: default_preset \"{name}\" is not defined in presets");
                    }
                    preset
                }
                None => None,
            },
        };

        let narrator = overrides
            .narrator
            .clone()
            .or_else(|| preset.map(|p| p.narrator.clone()));
        let Some(narrator) = narrator else {
            bail!("No narrator specified. Use --narrator option or configure a preset.");
        };
        let emotion = overrides
            .emotion
            .clone()
            .or_else(|| preset.map(VoicePreset::get_emotion_string))
            .unwrap_or_default();
        let params = overrides
            .params
            .or(preset.map(|p| p.params).unwrap_or_default());

        Ok(Voice {
            narrator,
            emotion,
            params,
        })
    }
}

pub fn list_presets(config: &Config) {
    println!("Available presets:");
    for preset in &config.presets {
        let marker = if Some(&preset.name) == config.default_preset.as_ref() {
            " (default)"
        } else {
            ""
        };
        let emotion = if preset.emotions.is_empty() {
            "normal".to_string()
        } else {
            preset.get_emotion_string()
        };
        let params = preset.params.describe();
        let params = if params.is_empty() {
            String::new()
        } else {
            format!(", {params}")
        };
        println!(
            "  {} - {} ({}{}){}",
            preset.name, preset.narrator, emotion, params, marker
        );
    }

    if let Some(ref default) = config.default_preset {
        println!("\nDefault preset: {default}");
    } else {
        println!("\nNo default preset set");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
default_preset = "karin-normal"

[[presets]]
name = "karin-normal"
narrator = "Natsuki Karin"
pitch = 10
speed = 110

[[presets]]
name = "karin-happy"
narrator = "Natsuki Karin"
emotions = [{ name = "hightension", value = 50 }]
pitch = 30
volume = 0.8
"#;

    fn sample() -> Config {
        toml::from_str(SAMPLE).unwrap()
    }

    fn with(f: impl FnOnce(&mut VoiceOverrides)) -> VoiceOverrides {
        let mut overrides = VoiceOverrides::default();
        f(&mut overrides);
        overrides
    }

    #[test]
    fn parses_optional_fields() {
        let config = sample();
        assert!(config.presets[0].emotions.is_empty());
        assert_eq!(config.presets[0].params.volume, None);
        assert_eq!(config.presets[1].params.volume, Some(0.8));

        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.default_preset, None);
        assert!(config.presets.is_empty());

        // An integer volume is accepted as well.
        let config: Config =
            toml::from_str("[[presets]]\nname = \"a\"\nnarrator = \"b\"\nvolume = 2\n").unwrap();
        assert_eq!(config.presets[0].params.volume, Some(2.0));
    }

    #[test]
    fn default_preset_is_used_without_options() {
        let voice = sample().resolve_voice(&VoiceOverrides::default()).unwrap();
        assert_eq!(voice.narrator, "Natsuki Karin");
        assert_eq!(voice.emotion, "");
        assert_eq!(voice.params.pitch, Some(10));
        assert_eq!(voice.params.speed, Some(110));
    }

    #[test]
    fn explicit_preset_replaces_default() {
        let voice = sample()
            .resolve_voice(&with(|o| o.preset = Some("karin-happy".into())))
            .unwrap();
        assert_eq!(voice.emotion, "hightension=50");
        assert_eq!(
            voice.params,
            VoiceParams {
                speed: None,
                pitch: Some(30),
                volume: Some(0.8),
            }
        );
    }

    #[test]
    fn cli_overrides_preset_fields() {
        let overrides = with(|o| {
            o.preset = Some("karin-happy".into());
            o.emotion = Some("sasayaki=50".into());
            o.params.speed = Some(150);
        });
        let voice = sample().resolve_voice(&overrides).unwrap();
        assert_eq!(voice.narrator, "Natsuki Karin");
        assert_eq!(voice.emotion, "sasayaki=50");
        assert_eq!(voice.params.speed, Some(150));
        assert_eq!(voice.params.pitch, Some(30));
        assert_eq!(voice.params.volume, Some(0.8));

        let voice = sample()
            .resolve_voice(&with(|o| {
                o.preset = Some("karin-happy".into());
                o.narrator = Some("Japanese Female 1".into());
            }))
            .unwrap();
        assert_eq!(voice.narrator, "Japanese Female 1");
        assert_eq!(voice.emotion, "hightension=50");
    }

    #[test]
    fn emotion_override_keeps_default_preset_pitch() {
        let voice = sample()
            .resolve_voice(&with(|o| o.emotion = Some("sasayaki=50".into())))
            .unwrap();
        assert_eq!(voice.emotion, "sasayaki=50");
        assert_eq!(voice.params.pitch, Some(10));
        assert_eq!(voice.params.speed, Some(110));
    }

    #[test]
    fn unknown_preset_is_an_error() {
        let err = sample()
            .resolve_voice(&with(|o| o.preset = Some("nope".into())))
            .unwrap_err();
        assert!(err.to_string().contains("--list-presets"));
    }

    #[test]
    fn narrator_is_required_without_preset() {
        let err = Config::default()
            .resolve_voice(&VoiceOverrides::default())
            .unwrap_err();
        assert!(err.to_string().contains("No narrator specified"));
    }

    #[test]
    fn saved_config_omits_unset_fields() {
        let toml = toml::to_string_pretty(&sample()).unwrap();
        let reparsed: Config = toml::from_str(&toml).unwrap();
        assert_eq!(reparsed.presets, sample().presets);
        assert!(!toml.contains("emotions = []"));
    }
}
