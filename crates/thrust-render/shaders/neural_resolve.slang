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
    float4 screen = images[frame->screen][id.xy];
    float3 color = saturate(screen.rgb + after - before);
    if (INTERIOR && frame->interior.chroma > 0.0) {
        float3 kept = screen.rgb * (luminance(color) / max(luminance(screen.rgb), 0.01));
        color = saturate(lerp(color, kept, frame->interior.chroma));
    }
    color = applyOverlay(frame, id.xy, color);
    if (frame->paperWhite > 0.0) color = encodeWide(frame, color, covered(frame, id.xy) ? 1.0 : screen.a);
    images[frame->screen][id.xy] = float4(color, 1.0);
}
