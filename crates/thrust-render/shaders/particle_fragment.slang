#include "particle_draw.slang"

[shader("fragment")]
float4 main(Corner corner): SV_Target {
    Frame* frame = push.frame;
    float behind = textures[frame->depth][uint2(corner.position.xy)].r;
    float gap = behind - corner.distance;
    if (gap <= 0.0) discard;
    float2 p = corner.place;
    float cover;
    if (corner.shape == SHAPE_CHIP) {
        cover = 1.0;
    } else if (corner.shape == SHAPE_STREAK) {
        float across = saturate(1.0 - p.x * p.x);
        cover = across * across * saturate(1.0 - p.y * p.y) * (0.35 + 0.65 * (p.y * 0.5 + 0.5));
    } else {
        cover = saturate(1.0 - dot(p, p));
        cover *= cover * saturate(gap / corner.depth);
    }
    if (cover <= 0.002) discard;
    float3 color = corner.color * cover;
    float opacity = corner.opacity * cover;
    if ((frame->features & USE_VOLUME) != 0) {
        float2 uv = (corner.position.xy + frame->jitter) / float2(frame->size);
        float4 fog = sampleFog(frame->fogSum, uv, fogSlice(min(corner.distance, FOG_FAR)) - 1.0);
        color = color * fog.a + fog.rgb * opacity;
    }
    return float4(min(color, 60000.0), max(opacity, saturate(luminance(color) * frame->exposure[0]) * 0.3 * cover));
}
