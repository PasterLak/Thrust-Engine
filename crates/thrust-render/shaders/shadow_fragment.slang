#include "shadow_common.slang"

[shader("fragment")]
void main(ShadowCorner corner) {
    if (CUTOUT) {
        float lod = clamp(log2(corner.footprint * 1600.0), 0.0, 5.0);
        uint slot = corner.albedo & 0xffff;
        float level = lod - float(int(corner.albedo) >> 16);
        if (textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], corner.uv, level).a <= 0.4 - lod * 0.04) discard;
    }
}
