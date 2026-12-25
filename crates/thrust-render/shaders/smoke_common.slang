#ifndef THRUST_SMOKE_COMMON
#define THRUST_SMOKE_COMMON

float2 smokeSpan(SmokeBox box, float3 origin, float3 direction, float limit) {
    float3 inverse = 1.0 / select(abs(direction) < 1e-5, float3(1e-5), direction);
    float3 a = (box.low - origin) * inverse;
    float3 b = (box.low + float3(box.count) * box.cell - origin) * inverse;
    float3 first = min(a, b);
    float3 last = max(a, b);
    return float2(max(max(first.x, first.y), max(first.z, 0.0)), min(min(last.x, last.y), min(last.z, limit)));
}

float4 smokeAt(SmokeBox box, float3 place) {
    float3 p = (place - box.low) / box.cell;
    float3 size = float3(box.count);
    if (any(p < 0.0) || any(p > size)) return float4(0.0, 0.0, 1.0, 1.0);
    float slice = clamp(p.z - 0.5, 0.0, size.z - 1.0);
    uint near = uint(slice);
    uint far = min(near + 1, box.count.z - 1);
    float2 inside = clamp(p.xy, 0.5, size.xy - 0.5);
    float2 whole = float2(box.tiles * box.count.x, (box.count.z + box.tiles - 1) / box.tiles * box.count.y);
    float2 a = (float2(near % box.tiles, near / box.tiles) * size.xy + inside) / whole;
    float2 b = (float2(far % box.tiles, far / box.tiles) * size.xy + inside) / whole;
    return lerp(textures[box.atlas].SampleLevel(samplers[1], a, 0.0), textures[box.atlas].SampleLevel(samplers[1], b, 0.0), slice - float(near));
}

float3 smokeFire(float heat) {
    float hot = saturate(heat * 0.2);
    float3 color = lerp(float3(1.0, 0.1, 0.008), float3(1.0, 0.36, 0.06), smoothstep(0.1, 0.45, hot));
    color = lerp(color, float3(1.0, 0.72, 0.32), smoothstep(0.45, 1.0, hot));
    return color * (hot * hot * smoothstep(0.1, 0.3, hot));
}

float smokeShadow(Frame* frame, float3 position, float3 direction) {
    float kept = 1.0;
    for (uint i = 0; i < frame->smokeCount; i++) {
        SmokeBox box = frame->smoke[i];
        float2 span = smokeSpan(box, position, direction, 1e9);
        if (span.x < span.y) kept *= smokeAt(box, position + direction * (span.x + min(box.cell, span.y - span.x) * 0.5)).z;
    }
    return kept;
}
#endif
