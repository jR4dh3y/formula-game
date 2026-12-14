//! Race-day scenery. Animate each shared mesh once, independent of the number of seats.
use crate::Session;
use bevy::{mesh::VertexAttributeValues, prelude::*};
use racecraft_sim::race::Phase;
use std::collections::HashMap;

#[derive(Component)]
pub struct Stand;

#[derive(Component)]
pub struct StartPair(pub u8);

/// Each near row and its coarse counterpart share the exact same origin.
/// Screen-door fades on the subpixel limbs expose different background
/// pixels as the camera travels. Switch a whole ten-seat row at a time.
pub(crate) fn crowd_range(material: &str) -> Option<bevy::camera::visibility::VisibilityRange> {
    use bevy::camera::visibility::VisibilityRange;
    const ROW_SWITCH: f32 = 98.;
    match material {
        "fans_seat" | "fans_static" => Some(VisibilityRange::abrupt(0., ROW_SWITCH)),
        "fans_far" => Some(VisibilityRange::abrupt(ROW_SWITCH, 440.)),
        "race_crowd" | "fans_bank" => Some(VisibilityRange::abrupt(0., 210.)),
        _ => None,
    }
}

struct Motion {
    handle: Handle<Mesh>,
    rest: Vec<[f32; 3]>,
    phase: f32,
    shoulder: Option<f32>,
}

#[derive(Component, Default)]
pub struct Scenery {
    groups: HashMap<AssetId<Mesh>, Motion>,
    elapsed: f32,
}

impl Scenery {
    // Keep the original glTF unmodified so restarting a session cannot bake
    // the last frame of a waving flag into its next rest pose.
    pub fn attach(
        &mut self,
        material: &str,
        source: &Mesh3d,
        meshes: &mut Assets<Mesh>,
    ) -> Option<Mesh3d> {
        let shoulder = match material {
            "fans_seat" => Some(0.97),
            "fans_bank" => Some(1.36),
            "race_flag" => None,
            _ => return None,
        };
        let id = source.0.id();
        let phase = self.groups.len() as f32 * 2.37;
        if let Some(group) = self.groups.get(&id) {
            return Some(Mesh3d(group.handle.clone()));
        }
        let mesh = meshes.get(id)?.clone();
        let rest = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)?
            .as_float3()?
            .to_vec();
        let handle = meshes.add(mesh);
        self.groups.insert(
            id,
            Motion {
                handle: handle.clone(),
                rest,
                phase,
                shoulder,
            },
        );
        Some(Mesh3d(handle))
    }
}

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

fn animate_group(mesh: &mut Mesh, group: &Motion, time: f32) {
    let Some(VertexAttributeValues::Float32x3(points)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        return;
    };
    if let Some(shoulder) = group.shoulder {
        // Ten fans per section. Keep feet fixed and give each seat a
        // different cadence, with larger arcs at the raised hands.
        let beats: [f32; 10] = std::array::from_fn(|i| {
            let offset = group.phase + i as f32 * 2.45;
            (offset + time * (3.6 + offset.sin())).sin()
                * (0.55 + 0.45 * (offset + time * 0.89).sin())
        });
        for (point, &[x, y, z]) in points.iter_mut().zip(&group.rest) {
            let beat = beats[(x / 0.63 + 5.).clamp(0., 9.) as usize];
            let upper = (y - shoulder + 0.42).max(0.);
            *point = [
                x + upper * beat * 0.070,
                y + upper * beat.abs() * 0.065,
                z + (y - shoulder).max(0.) * 0.22 * beat,
            ];
        }
    } else {
        let phase = time * 5.3 + group.phase;
        for (point, rest) in points.iter_mut().zip(&group.rest) {
            *point = wave(*rest, phase);
        }
        if let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
        {
            for (normal, &[x, y, z]) in normals.iter_mut().zip(&group.rest) {
                let tangent = Vec3::from(wave([x + 0.01, y, z], phase))
                    - Vec3::from(wave([x - 0.01, y, z], phase));
                let vertical = Vec3::from(wave([x, y + 0.01, z], phase))
                    - Vec3::from(wave([x, y - 0.01, z], phase));
                *normal = tangent.cross(vertical).normalize_or_zero().to_array();
            }
        }
    }
}

pub fn update(
    session: Res<Session>,
    time: Res<Time>,
    mut scenes: Query<&mut Scenery>,
    mut meshes: ResMut<Assets<Mesh>>,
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
    if session.paused {
        return;
    }
    for mut scene in &mut scenes {
        scene.elapsed += time.delta_secs();
        // Derive poses from absolute time. Skipping every other render
        // frame caused a visible beat against non-integral refresh rates.
        for group in scene.groups.values() {
            if let Some(mut mesh) = meshes.get_mut(&group.handle) {
                animate_group(&mut mesh, group, scene.elapsed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exactly_one_row_at_every_seating_distance() {
        let far = crowd_range("fans_far").unwrap();
        for material in ["fans_seat", "fans_static"] {
            let near = crowd_range(material).unwrap();
            assert!(near.is_abrupt() && far.is_abrupt() && !near.use_aabb && !far.use_aabb);
            for i in 0..4400 {
                let distance = i as f32 / 10.;
                assert_ne!(
                    near.is_visible_at_all(distance),
                    far.is_visible_at_all(distance)
                );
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
