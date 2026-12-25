#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    static const float ROOF_LOW = -100.0;
    static const float ROOF_HEIGHT = 400.0;
    Frame* frame = push.frame;
    float depth = frame->shadows == nullptr ? 0.0 : textures[frame->shadows->views[ROOF_VIEW].map].Load(int3(id.xy, 0)).r;
    images[frame->shelter][id.xy] = float4(depth * ROOF_HEIGHT + ROOF_LOW);
}
