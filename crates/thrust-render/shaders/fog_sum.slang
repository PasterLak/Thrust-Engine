#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    float3 light = float3(0.0);
    float open = 1.0;
    for (uint slice = 0; slice < FOG_SLICES; slice++) {
        uint2 pixel = id.xy + uint2(slice % FOG_GRID.x, slice / FOG_GRID.x) * FOG_TILE;
        float4 value = images[frame->fog][pixel];
        float stride = fogDistance(float(slice) + 1.0) - (slice == 0 ? 0.0 : fogDistance(float(slice)));
        float kept = exp(-value.a * stride);
        light += open * value.rgb * (1.0 - kept) / max(value.a, 1e-6);
        open *= kept;
        images[frame->fogSum][pixel] = float4(light, open);
    }
}
