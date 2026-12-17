//! User preferences. Automated runs never touch disk.
use crate::{
    camera::{Mode, Tuning},
    options::Options,
};
use racecraft_sim::Assists;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    #[serde(default = "vsync_default")]
    pub rewind: bool,
    #[serde(default)]
    pub team: String,
    #[serde(default)]
    pub weather: crate::sky::Weather,
    #[serde(default)]
    pub driver: String,
    pub aids: Assists,
    pub corner_braking: f64,
    pub racing_line: bool,
    #[serde(default = "full_ai_power")]
    pub ai_power: f64,
    #[serde(default = "classic_ai")]
    pub ai_style: racecraft_sim::AiStyle,
    #[serde(default)]
    pub engine_only: bool,
    pub camera: Mode,
    pub views: BTreeMap<String, Tuning>,
    #[serde(default)]
    pub graphics: crate::graphics::Quality,
    /// Detailed video settings; absent in older files, then derived from `graphics`.
    #[serde(default)]
    pub video: Option<crate::graphics::Video>,
    #[serde(default = "vsync_default")]
    pub vsync: bool,
    #[serde(default)]
    pub display: crate::hud::Settings,
    #[serde(default)]
    pub audio: crate::audio::Settings,
}

fn full_ai_power() -> f64 {
    1.
}

fn classic_ai() -> racecraft_sim::AiStyle {
    racecraft_sim::AiStyle::F1ce
}

fn vsync_default() -> bool {
    true
}

impl Preferences {
    pub fn defaults(options: &Options) -> Self {
        Self {
            rewind: true,
            team: options.team.clone(),
            weather: options.weather,
            driver: options.driver.clone(),
            aids: options.player_assists(),
            corner_braking: options.corner_braking,
            racing_line: options.assist_level > 0.,
            ai_power: options.ai_power,
            ai_style: options.ai_style,
            engine_only: options.engine_only,
            camera: options.camera,
            views: racecraft_sim::CarSpec::ERAS
                .iter()
                .map(|id| ((*id).into(), Tuning::for_car(id)))
                .collect(),
            graphics: options.graphics,
            video: None,
            vsync: options.vsync,
            display: crate::hud::Settings::default(),
            audio: crate::audio::Settings::default(),
        }
    }
    pub fn sanitize(&mut self) {
        self.team = match self.team.as_str() {
            "alfaromeo" => "audi".into(),
            "alphatauri" => "racingbulls".into(),
            _ => self.team.clone(),
        };
        if let Some(old) = self.views.remove("rb22") {
            self.views.entry("gen22".into()).or_insert(old);
        }
        for id in racecraft_sim::CarSpec::ERAS.iter() {
            self.views
                .entry((*id).into())
                .or_insert_with(|| Tuning::for_car(id));
        }
        // Upgrade only untouched views, preserving custom camera positions.
        for id in ["gen22", "gen26"] {
            if let Some(view) = self.views.get_mut(id) {
                let old = crate::camera::View {
                    height: 1.,
                    fore_aft: -0.18,
                    pitch: 3.,
                    fov: 64.,
                };
                let previous_chase = crate::camera::View {
                    height: 1.85,
                    fore_aft: -6.2,
                    pitch: 4.5,
                    fov: 54.,
                };
                let low_chase = crate::camera::View {
                    height: 1.29,
                    fore_aft: -5.2,
                    pitch: 6.9,
                    fov: 45.,
                };
                if view.chase == previous_chase || (id == "gen26" && view.chase == low_chase) {
                    view.chase = Tuning::for_car(id).chase;
                }
                if view.cockpit == old {
                    view.cockpit = Tuning::for_car(id).cockpit;
                }
            }
        }
        for value in [
            &mut self.aids.steering,
            &mut self.aids.braking,
            &mut self.aids.traction,
            &mut self.aids.stability,
            &mut self.corner_braking,
        ] {
            *value = if value.is_finite() {
                value.clamp(0., 1.)
            } else {
                1.
            };
        }
        for tuning in self.views.values_mut() {
            tuning.sanitize();
        }
        self.ai_power = if self.ai_power.is_finite() {
            self.ai_power.clamp(0.5, 1.)
        } else {
            1.
        };
        self.audio.sanitize();
        if let Some(video) = &mut self.video {
            video.sanitize();
        }
    }

    pub fn video(&self) -> crate::graphics::Video {
        self.video.unwrap_or_else(|| self.graphics.video())
    }
}

fn saved_preferences(bytes: &[u8]) -> Option<Preferences> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut prefs: Preferences = serde_json::from_value(value.clone()).ok()?;
    if value["aids"].get("auto_drs").is_none() {
        let aids = prefs.aids;
        prefs.aids.auto_drs = aids.steering > 0.
            || aids.braking > 0.
            || aids.traction > 0.
            || aids.stability > 0.
            || aids.automatic_gears;
    }
    // Migrate stock shadow settings while preserving manually tuned profiles.
    if let Some(mut saved) = prefs.video {
        use crate::graphics::Quality::*;
        let (cascades, distance) = match prefs.graphics {
            Low | Medium => (2, 90.),
            High => (3, 70.),
            Ultra => (4, 90.),
        };
        let current = prefs.graphics.video();
        if saved.shadow_cascades == cascades && saved.shadow_distance == distance {
            saved.shadow_cascades = current.shadow_cascades;
            saved.shadow_distance = current.shadow_distance;
        }
        if prefs.graphics >= High && saved.bloom == 0.08 {
            saved.bloom = 0.;
        }
        if saved == current {
            prefs.video = None;
        }
    }
    Some(prefs)
}

pub struct Store {
    path: Option<PathBuf>,
    saved: Preferences,
}
impl Store {
    pub fn load(options: &Options) -> (Self, Preferences) {
        let path = if cfg!(test) || options.frames.is_some() || options.quick_race {
            None
        } else {
            std::env::var_os("F1_SETTINGS")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("XDG_CONFIG_HOME")
                        .map(PathBuf::from)
                        .or_else(|| {
                            std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config"))
                        })
                        .map(|p| p.join("f1-racecraft/preferences.json"))
                })
        };
        let mut prefs = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| saved_preferences(&bytes))
            .unwrap_or_else(|| Preferences::defaults(options));
        prefs.sanitize();
        if options.ai_power_explicit {
            prefs.ai_power = options.ai_power;
        }
        prefs.engine_only |= options.engine_only;
        if options.ai_style_explicit {
            prefs.ai_style = options.ai_style;
        }
        if options.weather_explicit {
            prefs.weather = options.weather;
        }
        if options.camera_explicit {
            prefs.camera = options.camera;
        }
        if options.graphics_explicit {
            prefs.graphics = options.graphics;
            prefs.video = None;
        }
        if let Some(shadow_distance) = options.shadow_distance {
            prefs.video = Some(crate::graphics::Video {
                shadow_distance,
                ..prefs.video()
            });
        }
        if !options.vsync {
            prefs.vsync = false;
        }
        if options.drs_anywhere {
            prefs.aids.drs_anywhere = true;
        }
        if options.aids_explicit {
            let automatic_drs = prefs.aids.auto_drs;
            prefs.aids = options.player_assists();
            prefs.aids.auto_drs = automatic_drs && options.assist_level > 0.;
            prefs.corner_braking = options.corner_braking;
        }
        (
            Self {
                path,
                saved: prefs.clone(),
            },
            prefs,
        )
    }
    pub fn save(&mut self, prefs: Preferences) -> Result<(), String> {
        if prefs == self.saved {
            return Ok(());
        }
        if let Some(path) = &self.path {
            let write = || -> Result<(), Box<dyn std::error::Error>> {
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent)?;
                }
                let temporary = path.with_extension("json.tmp");
                std::fs::write(&temporary, serde_json::to_vec_pretty(&prefs)?)?;
                std::fs::rename(temporary, path)?;
                Ok(())
            };
            write().map_err(|e| format!("Could not save preferences: {e}"))?;
        }
        self.saved = prefs;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shadow_override_preserves_the_rest_of_the_preset() {
        let parse = |args: &[&str]| Options::parse(args.iter().map(|arg| (*arg).to_owned()));
        let options = parse(&[
            "--shadow-distance",
            "600",
            "--graphics",
            "high",
            "--benchmark",
            "out",
        ])
        .unwrap();
        let mut high = crate::graphics::Quality::High.video();
        high.shadow_distance = 600.;
        assert_eq!(Store::load(&options).1.video(), high);
        for distance in ["29", "601", "NaN", "inf"] {
            assert!(parse(&["--shadow-distance", distance]).is_err());
        }
    }

    #[test]
    fn migrate_stock_shadows_without_overwriting_custom_range() {
        use crate::graphics::Quality::*;
        let mut prefs = Preferences::defaults(&Options::parse(std::iter::empty()).unwrap());
        let load = |p: &Preferences| {
            saved_preferences(&serde_json::to_vec(p).unwrap())
                .unwrap()
                .video()
        };
        for (quality, cascades, distance) in [
            (Low, 2, 90.),
            (Medium, 2, 90.),
            (High, 3, 70.),
            (Ultra, 4, 90.),
        ] {
            prefs.graphics = quality;
            let mut old = quality.video();
            old.shadow_cascades = cascades;
            old.shadow_distance = distance;
            prefs.video = Some(old);
            assert_eq!(load(&prefs), quality.video());
            old.shadow_distance = 175.;
            prefs.video = Some(old);
            assert_eq!(load(&prefs), old);
        }
    }

    #[test]
    fn only_stock_gen26_chase_views_migrate() {
        let options = Options::parse(std::iter::empty()).unwrap();
        let mut prefs = Preferences::defaults(&options);
        let mut old = crate::camera::View {
            height: 1.85,
            fore_aft: -6.2,
            pitch: 4.5,
            fov: 54.,
        };
        prefs.views.get_mut("gen26").unwrap().chase = old;
        prefs.sanitize();
        assert_eq!(prefs.views["gen26"].chase, Tuning::for_car("gen26").chase);
        old = crate::camera::View {
            height: 1.29,
            fore_aft: -5.2,
            pitch: 6.9,
            fov: 45.,
        };
        prefs.views.get_mut("gen26").unwrap().chase = old;
        prefs.sanitize();
        assert_eq!(prefs.views["gen26"].chase, Tuning::for_car("gen26").chase);
        old.pitch += 1.;
        prefs.views.get_mut("gen26").unwrap().chase = old;
        prefs.sanitize();
        assert_eq!(prefs.views["gen26"].chase, old);
    }

    #[test]
    fn legacy_bloom_migration_preserves_custom_video() {
        let options = Options::parse(std::iter::empty()).unwrap();
        let mut prefs = Preferences::defaults(&options);
        for quality in [
            crate::graphics::Quality::High,
            crate::graphics::Quality::Ultra,
        ] {
            prefs.graphics = quality;
            let mut old = quality.video();
            old.bloom = 0.08;
            prefs.video = Some(old);
            let load =
                |p: &Preferences| saved_preferences(&serde_json::to_vec(p).unwrap()).unwrap();
            assert_eq!(load(&prefs).video().bloom, 0.);
            old.exposure = 0.5;
            prefs.video = Some(old);
            assert_eq!(load(&prefs).video(), old);
        }
    }

    #[test]
    fn legacy_aids_keep_unassisted_saves_manual_and_assisted_saves_automatic() {
        for assisted in [false, true] {
            let options = Options::parse(
                ["--assists", if assisted { "1" } else { "0" }]
                    .into_iter()
                    .map(str::to_owned),
            )
            .unwrap();
            let mut value = serde_json::to_value(Preferences::defaults(&options)).unwrap();
            value["aids"].as_object_mut().unwrap().remove("auto_drs");
            let restored = saved_preferences(&serde_json::to_vec(&value).unwrap()).unwrap();
            assert_eq!(restored.aids.auto_drs, assisted);
        }
    }

    #[test]
    fn saved_team_ids_follow_the_renamed_roster() {
        let options = Options::parse(std::iter::empty()).unwrap();
        for (old, new) in [("alfaromeo", "audi"), ("alphatauri", "racingbulls")] {
            let mut prefs = Preferences::defaults(&options);
            prefs.team = old.into();
            prefs.sanitize();
            assert_eq!(prefs.team, new);
        }
    }

    #[test]
    fn preferences_round_trip_aids_and_per_car_cameras() {
        let options = Options::parse(std::iter::empty()).unwrap();
        let mut prefs = Preferences::defaults(&options);
        prefs.team = "ferrari".into();
        prefs.driver = "leclerc".into();
        prefs.corner_braking = 0.35;
        prefs.engine_only = true;
        prefs.aids.automatic_gears = false;
        prefs.views.get_mut("gen22").unwrap().cockpit.height = 1.12;
        prefs.audio.engine = crate::audio::EngineChoice::V12;
        prefs.audio.opponents = 0.25;
        prefs.audio.proximity_chat = false;
        prefs.audio.radio = 0.62;
        prefs.display = crate::hud::Settings {
            layout: crate::hud::Layout::Gauges,
            map: crate::hud::MapMode::Nearby,
        };
        let path = std::env::temp_dir().join(format!("f1-prefs-{}.json", std::process::id()));
        let mut store = Store {
            path: Some(path.clone()),
            saved: Preferences::defaults(&options),
        };
        store.save(prefs.clone()).unwrap();
        let restored: Preferences = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(restored == prefs);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn modern_seat_defaults_migrate_without_resetting_custom_pitch() {
        let mut prefs = Preferences::defaults(&Options::parse(std::iter::empty()).unwrap());
        let old = crate::camera::View {
            height: 1.,
            fore_aft: -0.18,
            pitch: 3.,
            fov: 64.,
        };
        prefs.views.get_mut("gen26").unwrap().cockpit = old;
        let custom = crate::camera::View { pitch: 4., ..old };
        prefs.views.get_mut("gen22").unwrap().cockpit = custom;
        prefs.sanitize();
        assert_eq!(
            prefs.views["gen26"].cockpit,
            Tuning::for_car("gen26").cockpit
        );
        assert_eq!(prefs.views["gen22"].cockpit, custom);
    }

    #[test]
    fn legacy_modern_camera_key_migrates_without_overwriting_new_views() {
        let mut prefs = Preferences::defaults(&Options::parse(std::iter::empty()).unwrap());
        let mut old = crate::camera::Tuning::for_car("gen22");
        old.cockpit.height = 1.12;
        prefs.views.remove("gen22");
        prefs.views.insert("rb22".into(), old.clone());
        prefs.sanitize();
        assert_eq!(prefs.views["gen22"], old);
        assert!(!prefs.views.contains_key("rb22"));
        prefs
            .views
            .insert("rb22".into(), crate::camera::Tuning::for_car("rb6"));
        prefs.sanitize();
        assert_eq!(prefs.views["gen22"], old);
    }

    #[test]
    fn older_preferences_default_to_segment_display_and_full_circuit() {
        let prefs = Preferences::defaults(&Options::parse(std::iter::empty()).unwrap());
        let mut json = serde_json::to_value(&prefs).unwrap();
        json.as_object_mut().unwrap().remove("display");
        let restored: Preferences = serde_json::from_value(json).unwrap();
        assert_eq!(restored.display.layout, crate::hud::Layout::Segments);
        assert_eq!(restored.display.map, crate::hud::MapMode::FullCircuit);
    }
}
