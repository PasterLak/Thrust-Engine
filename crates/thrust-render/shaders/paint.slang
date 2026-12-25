float4 unpackColor(uint packed) {
    return float4(uint4(packed, packed >> 8, packed >> 16, packed >> 24) & 255) / 255.0;
}

float4 cornerPaint(float2 uv, out float2 finish) {
    uint rest = uint(uv.y);
    finish = float2(uint2(rest >> 8, rest >> 16) & 255) / 255.0;
    return unpackColor(uint(uv.x) | (rest << 24));
}

float3 weatherPaint(float3 albedo, float3 local, float coated, float upward, bool detailed) {
    float luma = dot(albedo, float3(0.3, 0.59, 0.11));
    albedo = lerp(albedo, float3(luma), 0.12 * (1.0 - coated));
    float height = max(local.y, 0.0);
    float shade = lerp(0.62, 1.0, smoothstep(0.0, 1.4, height)) * lerp(0.8, 1.0, smoothstep(-0.6, 0.2, upward));
    float grain = 0.5;
    float streak = 0.5;
    if (detailed) {
        grain = valueNoise3(local * 9.0) * 0.6 + valueNoise3(local * 1.7) * 0.4;
        streak = valueNoise3(local * float3(3.0, 0.6, 3.0));
    }
    float grime = (1.0 - smoothstep(0.0, 0.6, height)) * (0.5 + grain * 0.5) * 0.45;
    float3 dirt = float3(0.16, 0.13, 0.09) * (0.8 + luma * 0.4);
    albedo = lerp(albedo, dirt, grime * (1.0 - coated * 0.4));
    return albedo * ((0.88 + grain * 0.2) * (0.94 + streak * 0.08) * shade);
}

void corrode(inout Surface surface, float3 local, float amount) {
    if (amount <= 0.0) return;
    float patches = valueNoise3(local * 1.1) * 0.55 + valueNoise3(local * 3.9 + 11.0) * 0.3 + valueNoise3(local * 12.0 + 5.0) * 0.15;
    float streak = valueNoise3(local * float3(4.0, 0.45, 4.0) + 23.0);
    float threshold = lerp(0.92, 0.36, amount);
    float rust = smoothstep(threshold - 0.07, threshold + 0.07, patches * 0.8 + streak * 0.2 - local.y * 0.02);
    float tone = valueNoise3(local * 7.0 + 3.0);
    surface.albedo = lerp(surface.albedo, surface.albedo * float3(0.7, 0.52, 0.38), amount * 0.7);
    surface.albedo = lerp(surface.albedo, lerp(float3(0.045, 0.022, 0.011), float3(0.17, 0.068, 0.024), tone * tone), rust);
    surface.metal *= 1.0 - max(rust, amount * 0.6);
    surface.roughness = lerp(surface.roughness, 0.93, max(rust, amount * 0.5));
}

float applyPaint(Frame* frame, Hit hit, Triangle triangle, float3 weights, Material material, bool detailed, inout Surface surface) {
    float2 a, b, c;
    float4 paint = cornerPaint(triangle.a.uv, a) * weights.x;
    paint += cornerPaint(triangle.b.uv, b) * weights.y;
    paint += cornerPaint(triangle.c.uv, c) * weights.z;
    float2 finish = a * weights.x + b * weights.y + c * weights.z;
    InstanceRecord instance = frame->instances[hit.instance];
    float4 tint = unpackColor(instance.kind == 5 ? frame->guides[uint(instance.motion.x)].tint : instance.tint);
    float3 shade = pow(paint.rgb, 2.2) * lerp(float3(1.0), surface.albedo * pow(tint.rgb * 2.0, 2.2), paint.a);
    if (material.uvScale < 1.0) {
        float3 seen = pow(shade, 1.0 / 2.2);
        shade = pow(max(lerp(float3(dot(seen, float3(0.3, 0.59, 0.11))), seen, material.uvScale), 0.0), 2.2);
    }
    if (has(surface.flags, FLAG_WEATHERED)) shade = weatherPaint(shade, hit.local, step(0.5, paint.a), surface.shading.y, detailed);
    surface.albedo = shade;
    surface.roughness = finish.x;
    surface.metal = finish.y;
    if (finished(surface.finish, FINISH_RUSTED)) corrode(surface, hit.local, tint.a);
    return paint.a;
}
