static float2 encodeSky(float3 d) {
    d.y = max(d.y, 0.0);
    float2 p = d.xz / (abs(d.x) + d.y + abs(d.z));
    return float2(p.x + p.y, p.x - p.y) * 0.5 + 0.5;
}

static float3 skyRadiance(texture2d<float> skyMap, float3 direction, float lod) {
    float3 sky = skyMap.sample(smoothly, encodeSky(direction), level(lod)).rgb;
    float below = saturate(-direction.y * 6.0);
    return mix(sky, sky * float3(0.30, 0.28, 0.24), below);
}

static float3 agx(float3 color) {
    color = float3(dot(color, float3(0.842479, 0.0784336, 0.0792237)), dot(color, float3(0.0423283, 0.878468, 0.0791661)),
                   dot(color, float3(0.0423757, 0.0784336, 0.879142)));
    color = saturate((log2(max(color, 1e-10)) + 12.47393) / 16.5);
    float3 x2 = color * color;
    float3 x4 = x2 * x2;
    color = 15.5 * x4 * x2 - 40.14 * x4 * color + 31.96 * x4 - 6.868 * x2 * color + 0.4298 * x2 + 0.1191 * color - 0.00232;
    float grey = luminance(color);
    color = pow(max(color, 0.0), float3(1.42)) * 1.13;
    color = grey + 1.36 * (color - grey);
    color = float3(dot(color, float3(1.19688, -0.0980209, -0.0990297)), dot(color, float3(-0.0528969, 1.1519, -0.0989612)),
                   dot(color, float3(-0.0529716, -0.0980434, 1.15107)));
    return saturate(color);
}

static float3 applyFog(constant Frame& frame, texture2d<float> skyMap, float3 color, float3 direction, float away) {
    float density = 0.00047 + frame.mist * 0.00035 + frame.rain * 0.0057 + frame.snowfall * 0.0056;
    float slope = abs(direction.y) < 1e-3 ? 1e-3 : direction.y;
    float rise = clamp(away * slope / 7.0, -20.0, 20.0);
    float low = frame.mist * 0.009 * exp(-max(frame.eye[1], 0.0) / 7.0) * (1.0 - exp(-rise)) / slope * 7.0;
    float amount = 1.0 - exp(-away * density - clamp(low, 0.0, 20.0));
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return mix(color, skyRadiance(skyMap, bent, 3.0), amount);
}

static float4 finish(constant Frame& frame, float2 pixel, float3 color, float alpha) {
    float2 centered = pixel / frame.size - 0.5;
    color *= 1.0 - dot(centered, centered) * 0.45;
    float grain = hash21(pixel) - 0.5;
    return float4(agx(color * frame.exposure) + grain / 255.0, alpha);
}

static float3 environmentScale(float3 f0, float roughness, float facing) {
    float4 r = roughness * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

static float3 keySpecular(float3 normal, float3 view, float3 toward, float3 f0, float roughness) {
    float3 h = normalize(view + toward);
    float nl = saturate(dot(normal, toward));
    float nv = max(dot(normal, view), 1e-3);
    float nh = saturate(dot(normal, h));
    float a = max(roughness * roughness, 0.003);
    float a2 = a * a;
    float d = nh * nh * (a2 - 1.0) + 1.0;
    float distribution = a2 / max(d * d, 1e-9);
    float visibility = 0.25 / max(mix(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    float3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, h)), 5.0);
    return min(distribution * visibility * nl, 60.0) * fresnel;
}
