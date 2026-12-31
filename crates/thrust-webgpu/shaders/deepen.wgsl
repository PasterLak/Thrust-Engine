@group(1) @binding(0) var many: texture_depth_multisampled_2d;

@fragment
fn deepenFragment(@builtin(position) place: vec4<f32>) -> @builtin(frag_depth) f32 {
    return textureLoad(many, vec2<i32>(place.xy), 0);
}
