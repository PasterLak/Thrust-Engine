#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    float2 place = clamp(uv * float2(frame->neuralSize), 0.5, float2(frame->neuralSize) - 0.5) / float2(frame->outputSize);
    float3 before = textures[frame->neuralColor].SampleLevel(samplers[1], place, 0.0).rgb;
    float3 after = textures[frame->neuralOutput].SampleLevel(samplers[1], place, 0.0).rgb;
    float3 color = saturate(images[frame->screen][id.xy].rgb + after - before);
    images[frame->screen][id.xy] = float4(applyOverlay(frame, id.xy, color), 1.0);
}
