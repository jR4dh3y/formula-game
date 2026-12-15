//! Bevy shader fixes and motion-blur sampling optimizations.

use bevy::{asset::io::embedded::EmbeddedAssetRegistry, prelude::*};
use std::path::{Path, PathBuf};

// Bevy 0.20 initializes only the base normal when reading the normal prepass.
// Patch the loaded library because PbrPlugin starts loading it during registration.
fn clearcoat_normals(
    mut events: MessageReader<AssetEvent<Shader>>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else {
            continue;
        };
        let Some(shader) = shaders.get(*id) else {
            continue;
        };
        if shader.path != "embedded://bevy_pbr/render/pbr_fragment.wesl" {
            continue;
        }
        let guard = "@if(!LOAD_PREPASS_NORMALS) {";
        let source = shader.source.as_str();
        if !source.contains(guard) {
            warn!("Bevy normal prepass changed, skipping clearcoat fix");
            continue;
        }
        let patched = source.replacen(
            guard,
            r#"@if(LOAD_PREPASS_NORMALS && STANDARD_MATERIAL_CLEARCOAT)
        pbr_input.clearcoat_N = normalize(pbr_input.world_normal);
@if(!LOAD_PREPASS_NORMALS) {"#,
            1,
        );
        shaders.get_mut(*id).unwrap().source = bevy::shader::Source::Wesl(patched.into());
        debug!("Initialized clearcoat normals for prepass lighting");
    }
}

pub fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        clearcoat_normals.after(bevy::asset::AssetEventSystems),
    );
    let embedded = app.world().resource::<EmbeddedAssetRegistry>();
    embedded.insert_asset(
        PathBuf::new(),
        Path::new("bevy_post_process/motion_blur/motion_blur.wesl"),
        include_bytes!("motion_blur.wesl").as_slice(),
    );
}
