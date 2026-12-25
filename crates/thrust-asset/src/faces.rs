use crate::AssetStore;
use std::path::Path;
use thrust_core::{Error, Result};

pub fn morph_names(store: &AssetStore, source: &str) -> Result<Vec<String>> {
    let bytes = store.cooked(source, "morphs", |path| Ok(list(path)?.join("\n").into_bytes()))?;
    let text = std::str::from_utf8(&bytes).map_err(Error::wrap("asset.morphs", source))?;
    let names = text.split('\n').map(str::to_owned);
    Ok(if text.is_empty() {
        Vec::new()
    } else {
        names.collect()
    })
}

fn list(path: &Path) -> Result<Vec<String>> {
    let document = gltf::Gltf::open(path).map_err(Error::wrap("asset.gltf", path.display()))?;
    let mut names = Vec::new();
    for node in document.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let targets = mesh.primitives().map(|part| part.morph_targets().len());
        let extras = mesh.extras().as_ref();
        let extras = extras
            .and_then(|extras| gltf::json::deserialize::from_str::<gltf::json::Value>(extras.get()).ok());
        let given = extras.as_ref().map(|extras| &extras["targetNames"]);
        names.extend((0..targets.max().unwrap_or(0)).map(|target| {
            let name = given.and_then(|names| names[target].as_str());
            name.unwrap_or_default().replace('\n', " ")
        }));
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_order_of_the_weights() -> Result<()> {
        let target = r#"{"POSITION":0}"#;
        let mesh = |targets: usize, extras: &str| {
            let targets = vec![target; targets].join(",");
            format!(r#"{{"primitives":[{{"attributes":{{"POSITION":0}},"targets":[{targets}]}}]{extras}}}"#)
        };
        let named = mesh(2, r#","extras":{"targetNames":["jawOpen","mouthPucker"]}"#);
        let text = format!(
            r#"{{"asset":{{"version":"2.0"}},"scenes":[],"nodes":[{{"mesh":0}},{{}},{{"mesh":1}}],"meshes":[{},{named}],
            "buffers":[{{"byteLength":12,"uri":"none.bin"}}],"bufferViews":[{{"buffer":0,"byteLength":12}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":1,"type":"VEC3","min":[0,0,0],"max":[0,0,0]}}]}}"#,
            mesh(1, "")
        );
        let path = std::env::temp_dir().join(format!("thrust-faces-{}.gltf", std::process::id()));
        std::fs::write(&path, text).map_err(Error::wrap("asset.test", path.display()))?;
        let names = list(&path);
        std::fs::remove_file(&path).map_err(Error::wrap("asset.test", path.display()))?;
        assert_eq!(names?, ["", "jawOpen", "mouthPucker"]);
        Ok(())
    }
}
