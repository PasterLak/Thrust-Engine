#include "line_draw.slang"
#include "open_share.slang"

static const float THROUGH = 0.18;

[shader("fragment")]
float4 main(Stroke stroke): SV_Target {
    Frame* frame = push.frame;
    float cover = saturate(stroke.reach + 0.5 - abs(stroke.across));
    if (cover <= 0.0) discard;
    float distance = seenFrom(frame, frame->eye, stroke.place);
    float2 uv = stroke.position.xy / float2(frame->outputSize);
    float opacity = stroke.color.a * cover * lerp(THROUGH, 1.0, openShare(frame, uv, distance * 0.996 - 0.01));
    float3 color = stroke.color.rgb;
    if (frame->paperWhite > 0.0 && frame->neuralSize.x == 0) color = encodeWide(frame, color, 1.0);
    return float4(color * opacity, opacity);
}
