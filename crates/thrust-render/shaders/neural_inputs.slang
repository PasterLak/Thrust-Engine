#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->neuralSize)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->neuralSize);
    float2 inner = uv * float2(frame->size);
    images[frame->neuralColor][id.xy] = float4(textures[frame->screen].SampleLevel(samplers[1], uv, 0.0).rgb, 1.0);
    images[frame->neuralMotion][id.xy] = float4(images[frame->motion][uint2(inner)].xy * float2(frame->neuralSize), 0.0, 0.0);
}
