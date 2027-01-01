mod attached;
mod backdrop;
#[cfg(not(target_family = "wasm"))]
mod carving;
mod cluster;
mod etc2;
mod faces;
mod fur;
mod light_profile;
mod locks;
mod material;
mod mesh;
mod model;
mod needles;
mod pages;
mod picture;
mod plain;
mod reduce;
mod repaint;
mod rig;
mod scene_file;
mod shatter;
mod simplify;
mod splats;
mod stamp;
mod store;
mod strands;
mod texture;
#[cfg(feature = "updates")]
mod update;
#[cfg(target_family = "wasm")]
mod without_meshopt;

pub use backdrop::{Backdrop, BackdropSun};
#[cfg(not(target_family = "wasm"))]
pub use carving::{CarvedGroup, CarvedPatch, Carving, carve, carve_parts};
pub use cluster::{Cluster, Clusters, add_coarse, bounding_sphere, build_clusters};
pub use faces::morph_names;
pub use fur::Fur;
pub use light_profile::{LightProfile, PROFILE_COLUMNS, PROFILE_ROWS};
pub use locks::Locks;
pub use material::MaterialSource;
pub use mesh::{Mesh, Vertex, decode_normal, encode_normal};
pub use model::{Detail, Model, ModelPart, load_model};
pub use pages::{PAGE_BYTES, PageLayout, PagedTexture, open_pages};
pub use picture::{Note, load_pfm, read_png_notes, save_hdr, save_pfm, save_png, save_png_with_notes};
pub use plain::write_plain_pack;
pub use reduce::{Reduced, Reduction, reduce_rig};
pub use repaint::Paint;
pub use rig::{
    Bind, Channel, Clip, Influence, Interpolation, Joint, Local, MorphDelta, Rig, RigPart, Skeleton, Track,
    load_rig, read_rig,
};
pub use shatter::{Bond, Shard, seeds, shatter};
pub use simplify::simplify_surface;
pub use splats::{Splat, Splats};
pub use store::AssetStore;
pub use strands::Strands;
pub use texture::{
    Texture, TextureCoding, TextureJob, TextureKind, decode_heights, decode_picture, load_texture,
    load_texture_as, load_textures, mean_color, texture_size,
};
#[cfg(feature = "updates")]
pub use update::{UpdateKey, UpdateProof, apply_update, make_update};
