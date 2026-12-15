//! Race-day scenery. Fans and waving flags animate in a GPU vertex shader via
//! a shared material uniform + per-instance `MeshTag` phase, avoiding per-frame
//! CPU mesh mutations, bounds recalculations, and vertex slab reallocations.
use crate::Session;
use bevy::{
    mesh::MeshTag,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Face},
    shader::ShaderRef,
};
use racecraft_sim::race::Phase;
use std::collections::HashMap;

#[derive(Component)]
pub struct Stand;

#[derive(Component)]
pub struct StartPair(pub u8);

/// GPU vertex-animation parameters for race-day fans and waving flags.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct TracksideMotion {
    /// `(elapsed, prev_elapsed, shoulder, 0.0)`: `shoulder >= 0.0` animates
    /// cheering crowd fans; `shoulder < 0.0` animates waving flags.
    #[uniform(100)]
    pub params: Vec4,
}

impl MaterialExtension for TracksideMotion {
    fn vertex_shader() -> ShaderRef {
        "embedded://f1_the_game/trackside.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://f1_the_game/trackside_prepass.wesl".into()
    }
}

pub type TracksideMaterial = ExtendedMaterial<StandardMaterial, TracksideMotion>;

pub struct TracksidePlugin;

impl Plugin for TracksidePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "trackside.wesl");
        bevy::asset::embedded_asset!(app, "trackside_prepass.wesl");
        app.add_plugins(MaterialPlugin::<TracksideMaterial>::default());
    }
}

/// Near and distant rows share a pivot and complementary dither masks.
pub(crate) fn crowd_range(material: &str) -> Option<bevy::camera::visibility::VisibilityRange> {
    use bevy::camera::visibility::VisibilityRange;
    let transition = 85.0..111.0;
    let (start_margin, end_margin) = match material {
        "fans_seat" | "fans_static" => (0.0..0.0, transition),
        "fans_far" => (transition, 380.0..440.0),
        "race_crowd" | "fans_bank" => (0.0..0.0, 165.0..210.0),
        _ => return None,
    };
    Some(VisibilityRange {
        start_margin,
        end_margin,
        use_aabb: false,
    })
}

#[derive(Component, Default)]
pub struct Scenery {
    phases: HashMap<AssetId<Mesh>, f32>,
    materials: HashMap<(u8, AssetId<StandardMaterial>), Handle<TracksideMaterial>>,
    elapsed: f32,
}

impl Scenery {
    pub fn attach(
        &mut self,
        material: &str,
        source_mesh: &Mesh3d,
        source_material: &MeshMaterial3d<StandardMaterial>,
        standard_materials: &Assets<StandardMaterial>,
        trackside_materials: &mut Assets<TracksideMaterial>,
    ) -> Option<(MeshMaterial3d<TracksideMaterial>, MeshTag)> {
        let (kind, shoulder) = match material {
            "fans_seat" => (0u8, 0.97_f32),
            "fans_bank" => (1u8, 1.36_f32),
            "race_flag" => (2u8, -1.0_f32),
            _ => return None,
        };
        let next_phase = self.phases.len() as f32 * 2.37;
        let phase = *self.phases.entry(source_mesh.0.id()).or_insert(next_phase);
        let mat_id = source_material.0.id();
        let handle = if let Some(existing) = self.materials.get(&(kind, mat_id)) {
            existing.clone()
        } else {
            let mut base = standard_materials.get(mat_id)?.clone();
            if kind == 2 {
                // Match road::calibrate for `race_flag`.
                base.double_sided = true;
                base.cull_mode = None;
                base.perceptual_roughness = 0.91;
            } else {
                // Match road::calibrate for matte crowd fabric and skin.
                base.cull_mode = Some(Face::Back);
                base.double_sided = false;
                base.perceptual_roughness = 0.97;
                base.reflectance = 0.12;
                base.metallic = 0.;
            }
            let created = trackside_materials.add(ExtendedMaterial {
                base,
                extension: TracksideMotion {
                    params: Vec4::new(0., 0., shoulder, 0.),
                },
            });
            self.materials.insert((kind, mat_id), created.clone());
            created
        };
        Some((MeshMaterial3d(handle), MeshTag::new(phase.to_bits())))
    }
}

#[cfg(test)]
fn wave([x, y, z]: [f32; 3], phase: f32) -> [f32; 3] {
    // Two travelling waves. Displacement and sag vanish at the mast.
    let u = x / 2.52;
    let billow = (x * 3.2 - phase + y * 0.8).sin();
    let flutter = (x * 6.8 - phase * 1.73 - y * 0.9).sin();
    [
        x - 0.18 * u * u,
        y - u * u * (0.21 + 0.065 * flutter),
        z + u * (0.35 * billow + 0.09 * flutter),
    ]
}

pub fn update(
    session: Res<Session>,
    time: Res<Time>,
    mut scenes: Query<&mut Scenery>,
    mut trackside_materials: ResMut<Assets<TracksideMaterial>>,
    lights: Query<(&StartPair, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !session.ready {
        return;
    }
    let lit = match session.race.phase {
        Phase::Countdown { lights, .. } => lights,
        _ => 0,
    };
    for (id, handle) in &lights {
        let on = id.0 < lit;
        let color = if on {
            Color::srgb(1., 0.04, 0.01)
        } else {
            Color::srgb(0.14, 0.01, 0.01)
        };
        if materials
            .get(&handle.0)
            .is_some_and(|m| m.base_color != color)
        {
            if let Some(mut mat) = materials.get_mut(&handle.0) {
                mat.base_color = color;
                mat.emissive = if on {
                    LinearRgba::rgb(7., 0.006, 0.)
                } else {
                    LinearRgba::BLACK
                };
                mat.unlit = on;
            }
        }
    }
    let dt = if session.paused {
        0.
    } else {
        time.delta_secs()
    };
    for mut scene in &mut scenes {
        let prev = scene.elapsed;
        scene.elapsed += dt;
        let elapsed = scene.elapsed;
        for handle in scene.materials.values() {
            if session.paused
                && trackside_materials
                    .get(handle)
                    .is_some_and(|m| m.extension.params.y == elapsed)
            {
                continue;
            }
            if let Some(mut mat) = trackside_materials.get_mut(handle) {
                mat.extension.params.x = elapsed;
                mat.extension.params.y = prev;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seating_rows_share_a_transition_without_gaps() {
        let far = crowd_range("fans_far").unwrap();
        for material in ["fans_seat", "fans_static"] {
            let near = crowd_range(material).unwrap();
            assert!(!near.is_abrupt() && !far.is_abrupt() && !near.use_aabb && !far.use_aabb);
            assert_eq!(near.end_margin, far.start_margin);
            for i in 0..4400 {
                let distance = i as f32 / 10.;
                assert!(near.is_visible_at_all(distance) || far.is_visible_at_all(distance));
            }
        }
    }
    #[test]
    fn cloth_is_anchored_and_moves_at_the_free_edge() {
        for time in [0., 1., 2., 3.] {
            assert_eq!(wave([0., 1.53, 0.], time), [0., 1.53, 0.]);
        }
        assert_ne!(wave([2.52, 0., 0.], 0.), wave([2.52, 0., 0.], 2.));
    }
}
