#include "glow.slang"

static const int LAST_LEVEL = 6;

float3 bright(float3 light) {
    return STUDIO ? max(light - (INTERIOR ? push.frame->interior.bloomFloor : 1.1), 0.0) : light;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    float2 size = glowSize(frame);
    if (any(float2(id.xy) >= size)) return;
    float2 uv = (float2(id.xy) + 0.5) / size;
    float3 sum = bright(textures[frame->resolved].Load(int3(id.xy, int(GLOW_LEVEL))).rgb);
    for (int level = int(GLOW_LEVEL) + 1; level <= LAST_LEVEL; level++) {
        sum += bright(smoothTexture(frame->resolved, uv, levelSize(frame, float(level)), float(level)));
    }
    images[frame->bloom][id.xy] = float4(sum, 1.0);
}
