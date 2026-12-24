fragment float4 sky_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d<float> skyMap [[texture(3)]]) {
    float2 pixel = upward(frame, in.position);
    float3 light = frame.light;
    float3 lightColor = frame.lightColor;
    float3 sun = frame.sun;
    float3 direction = normalize(float3(frame.forward) + float3(frame.right) * (in.corner.x * frame.tanX) + float3(frame.up) * (in.corner.y * frame.tanY));
    float3 color = skyRadiance(skyMap, direction, 0.0);
    float height = max(direction.y, 0.0);
    float veil = 0.0;
    if (height > 0.01) {
        float2 p = direction.xz / (height + 0.12) * 1.6 - frame.windHeading * frame.time * 0.012;
        float body = fbm(p) * 0.7 + fbm(p * 3.1 + 7.0) * 0.3;
        veil = ramp(0.68 - frame.cloudCover * 0.5, 0.84 - frame.cloudCover * 0.45, body) * ramp(0.01, 0.12, height);
        float3 bright = frame.ambient[0].rgb * 1.35 + lightColor * (0.12 + 0.5 * pow(max(dot(direction, light), 0.0), 8.0)) * (1.0 - frame.rain * 0.8);
        color = mix(color, mix(bright, frame.ambient[0].rgb * 0.8, ramp(0.6, 1.0, body)), veil * 0.9);
    }
    float dark = ramp(0.05, -0.18, sun.y);
    if (dark > 0.0 && direction.y > 0.0) {
        float2 grid = encodeSky(direction) * 420.0;
        float2 cell = floor(grid);
        float seed = hash21(cell);
        if (seed > 0.985) {
            float2 center = float2(hash21(cell + 7.1), hash21(cell + 3.7)) * 0.6 + 0.2;
            float falloff = saturate(1.0 - length(grid - cell - center) * 3.5);
            color += falloff * falloff * (seed - 0.985) * 9.0 * dark * (1.0 - veil) * saturate(direction.y * 6.0);
        }
        float far = sqrt(max(2.0 - 2.0 * dot(direction, float3(frame.moon)), 0.0));
        float disc = ramp(0.0158, 0.0147, far) * dark * (1.0 - veil);
        color = mix(color, float3(0.80, 0.81, 0.78), disc);
        color += (exp(-far * 42.0) * 0.011 + exp(-far * 11.0) * 0.0022) * dark * float3(0.75, 0.85, 1.0);
    }
    if (sun.y > -0.02) {
        color += ramp(0.99996, 0.99998, dot(direction, sun)) * lightColor * 60.0 * (1.0 - veil) * (1.0 - frame.night);
    }
    return finish(frame, pixel, applyFog(frame, skyMap, color, direction, 400.0), 1.0);
}

fragment float4 copy_fragment(ScreenOut in [[stage_in]], constant float4& texel [[buffer(8)]], texture2d<float> sourceMap [[texture(9)]]) {
    float2 uv = float2(in.corner.x * 0.5 + 0.5, 0.5 - in.corner.y * 0.5);
    float3 center = sourceMap.sample(smoothly, uv).rgb;
    if (texel.z > 0.0) {
        float3 ring = sourceMap.sample(smoothly, uv + float2(texel.x, 0.0)).rgb + sourceMap.sample(smoothly, uv - float2(texel.x, 0.0)).rgb;
        ring += sourceMap.sample(smoothly, uv + float2(0.0, texel.y)).rgb + sourceMap.sample(smoothly, uv - float2(0.0, texel.y)).rgb;
        center = saturate(center + (center - ring * 0.25) * texel.z);
    }
    return float4(center, 1.0);
}
