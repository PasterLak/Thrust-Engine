#include "quad_common.slang"

float4 sheetTexel(int2 texel, int4 area) {
    texel = clamp(texel, area.xy, area.xy + area.zw - 1);
    return unpackColor(push.sheet[uint(texel.y) * push.sheetSize.x + uint(texel.x)]);
}

float4 sheetColor(float2 at, int4 area) {
    int2 corner = int2(floor(at - 0.5));
    float2 part = at - 0.5 - float2(corner);
    float4 above = lerp(sheetTexel(corner, area), sheetTexel(corner + int2(1, 0), area), part.x);
    float4 below = lerp(sheetTexel(corner + int2(0, 1), area), sheetTexel(corner + int2(1, 1), area), part.x);
    return lerp(above, below, part.y);
}

float4 picture(uint fill, float2 place, uint4 source) {
    float2 at = float2(source.xy) + place * float2(source.zw);
    float2 low = float2(source.xy) + 0.5;
    float2 high = float2(source.xy + source.zw) - 0.5;
    if (fill == SHEET) return sheetColor(at, int4(source));
    if (fill == SHARP) return textures[push.atlas].Load(int3(int2(clamp(at, low, high)), 0));
    uint2 extent;
    textures[push.atlas].GetDimensions(extent.x, extent.y);
    return textures[push.atlas].SampleLevel(samplers[1], clamp(at, low, high) / float2(extent), 0.0);
}

float roundedDistance(float2 at, float2 extent, float radius) {
    float2 q = abs(at - extent * 0.5) - extent * 0.5 + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float4 mixColors(float4 from, float4 to, float share) {
    float alpha = lerp(from.a, to.a, share);
    return float4(lerp(from.rgb * from.a, to.rgb * to.a, share) / max(alpha, 1e-5), alpha);
}

[shader("fragment")]
float4 main(Point point): SV_Target {
    Quad quad = push.quads[point.index];
    int4 clip = int4(unpackPairs(quad.clip) << 16) >> 16;
    int2 pixel = int2(point.position.xy);
    if (any(pixel < clip.xy) || any(pixel >= clip.zw)) discard;
    if ((quad.style & TRIANGLE) != 0 && point.place.x + point.place.y > 1.0) discard;
    float4 color = lerp(unpackColor(quad.colors[0]), unpackColor(quad.colors[1]), point.place.y);
    uint fill = quad.style & 255;
    if (fill != PLAIN) {
        float4 found = picture(fill, point.place, unpackPairs(quad.source));
        found.rgb *= unpackColor(quad.border).rgb;
        float2 lost = float2((uint2(quad.style) >> uint2(16, 24)) & 255) / 255.0;
        float grey = dot(found.rgb, float3(0.299, 0.587, 0.114));
        color *= float4(lerp(found.rgb, float3(grey), lost.x) * (1.0 - lost.y), found.a);
    }
    float2 extent = float2(length(quad.along), length(quad.down));
    float2 at = point.place * extent;
    if (quad.radius > 0.0) {
        float distance = roundedDistance(at, extent, min(quad.radius, min(extent.x, extent.y) * 0.5));
        if (quad.borderWidth > 0.0) color = mixColors(color, unpackColor(quad.border), saturate(distance + quad.borderWidth + 0.5));
        color.a *= saturate(0.5 - distance);
    } else if (quad.borderWidth > 0.0) {
        float2 inside = min(at, extent - at);
        if (min(inside.x, inside.y) < quad.borderWidth) color = unpackColor(quad.border);
    }
    if (push.paperWhite > 0.0) color.rgb = pow(color.rgb, 2.2) * (push.paperWhite / 80.0);
    return float4(color.rgb * color.a, (quad.style & GLOW) != 0 ? 0.0 : color.a);
}
