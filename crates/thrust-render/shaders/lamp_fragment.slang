#include "lamp_common.slang"

[shader("fragment")]
void main(LampCorner corner) {
    float clearance = push.frame->interior.shadows->views[push.source].clearance;
    if (dot(corner.away, corner.away) < clearance * clearance) discard;
    if (CUTOUT) {
        static const float LOD = 1.678;
        uint slot = corner.albedo & 0xffff;
        float level = LOD - float(int(corner.albedo) >> 16);
        if (corner.albedo != NO_TEXTURE && textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], corner.uv, level).a <= 0.4 - LOD * 0.04) discard;
    }
}
