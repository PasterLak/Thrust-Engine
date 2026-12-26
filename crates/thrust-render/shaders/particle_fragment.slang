#include "particle_draw.slang"

float mirroredCover(Frame* frame, Corner corner, float depth) {
    uint2 pixel = uint2(corner.position.xy);
    if (textures[frame->material][pixel].z <= 0.75 || depth >= FAR) return 0.0;
    float2 uv = pixelUv(frame, pixel);
    float3 direction = primaryDirection(frame, uv);
    float3 from = primaryOrigin(frame, uv) + direction * depth;
    float3 normal = decodeOct(textures[frame->normals][pixel].xy);
    float3 mirror = reflect(direction, normal);
    float3 away = corner.center - from;
    float along = dot(away, mirror);
    if (along <= 0.0) return 0.0;
    float size = corner.size + along * 0.012;
    float3 gap = away - mirror * along;
    float cover = saturate(1.0 - dot(gap, gap) / (size * size));
    float fresnel = 0.022 + 0.978 * pow(1.0 - saturate(-dot(direction, normal)), 5.0);
    return cover * cover * fresnel * (corner.size * corner.size) / (size * size);
}

[shader("fragment")]
float4 main(Corner corner): SV_Target {
    Frame* frame = push.frame;
    float behind = textures[frame->depth][uint2(corner.position.xy)].r;
    float gap = behind - corner.distance;
    if (push.source == 1) {
        float share = mirroredCover(frame, corner, behind);
        if (share <= 0.0005) discard;
        return float4(min(corner.color * share, 60000.0), 0.0);
    }
    if (gap <= 0.0) discard;
    float2 p = corner.place;
    float cover;
    if (corner.shape == SHAPE_CHIP) {
        cover = 1.0;
    } else if (corner.shape == SHAPE_TRAIL) {
        float across = saturate(1.0 - p.x * p.x);
        cover = across * across * (1.0 - p.y) * (1.0 - p.y) * saturate(gap / corner.depth);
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
