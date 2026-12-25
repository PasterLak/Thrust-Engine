#include "rut_common.slang"

float band(float x, float from, float to, float soft) {
    return smoothstep(from - soft, from + soft, x) * (1.0 - smoothstep(to - soft, to + soft, x));
}

float oval(float2 p, float2 radius, float soft) {
    float2 r = max(radius, float2(soft));
    float edge = soft / min(r.x, r.y);
    float coverage = sqrt(saturate(radius.x * radius.y / (r.x * r.y)));
    return (1.0 - smoothstep(1.0 - edge, 1.0 + edge, length(p / r))) * coverage;
}

[shader("fragment")]
float4 main(Mark mark): SV_Target {
    Ruts* ruts = push.frame->ruts;
    if (push.source == 1) return float4(ruts->fade, 1.0, 1.0);
    float soft = max(ruts->texel.x, ruts->texel.y) * 0.5;
    float2 extent = mark.shape.xy;
    uint kind = uint(mark.shape.z + 0.5);
    float across = abs(mark.local.x);
    float along = 1.0 - smoothstep(extent.y - soft, extent.y + soft, abs(mark.local.y));
    float2 value;
    if (kind == 0) {
        value = float2(band(across, extent.x * 0.58, extent.x, soft) * along);
    } else if (kind == 1) {
        float tyre = max(extent.x * 0.16, 0.14);
        value = float2(band(across, extent.x - tyre * 2.0, extent.x, soft) * along * 0.8);
    } else if (kind == 2) {
        value = float2(0.0, oval(mark.local, extent, soft));
    } else {
        float2 hoof = float2(extent.x, extent.y * 0.4);
        float2 shift = float2(0.0, extent.y * 0.5);
        value = float2(0.0, max(oval(mark.local - shift, hoof, soft), oval(mark.local + shift, hoof, soft)));
    }
    return float4(value * saturate(mark.shape.w), 0.0, 0.0);
}
