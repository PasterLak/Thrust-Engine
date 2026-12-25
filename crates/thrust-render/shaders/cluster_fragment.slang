#include "cluster_draw.slang"

[shader("fragment")]
uint main(Corner corner, uint id: SV_PrimitiveID): SV_Target {
    if (CUTOUT && corner.albedo != NO_TEXTURE) {
        Frame* frame = push.frame;
        float2 ndc = (corner.position.xy + frame->jitter) / float2(frame->size) * 2.0 - 1.0;
        float distance = length(float3(ndc * float2(frame->tanX, frame->tanY), 1.0)) / corner.position.w;
        float footprint = distance * 2.0 * frame->tanY / float(frame->size.y);
        float lod = clamp(log2(footprint * 1600.0), 0.0, 5.0);
        uint slot = corner.albedo & 0xffff;
        float level = lod - float(int(corner.albedo) >> 16);
        if (textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], corner.uv, level).a <= 0.4 - lod * 0.04) discard;
    }
    return id;
}
