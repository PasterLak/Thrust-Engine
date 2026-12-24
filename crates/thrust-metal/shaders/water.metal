static float2 ripple(float time, float2 p, float2 heading, float span, float speed) {
    float phase = dot(p, heading) * 6.2831853 / span - time * speed;
    float seen = 1.0 - smoothstep(0.25, 0.6, fwidth(dot(p, heading)) / span);
    return heading * (seen * cos(phase + 1.7 * valueNoise(p / span * 0.7)));
}

fragment float4 water_fragment(MeshOut in [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d<float> skyMap [[texture(3)]],
                               depth2d_array<float> shadowMap [[texture(4)]]) {
    float2 pixel = upward(frame, in.position);
    float3 light = frame.light;
    float3 lightColor = frame.lightColor;
    float time = frame.time;
    float3 toEye = float3(frame.eye) - in.world;
    float away = length(toEye);
    float3 view = toEye / away;
    float2 p = in.world.xz;
    float2 along = frame.windHeading;
    float2 across = float2(-along.y, along.x);
    float calm = 1.0 / (1.0 + away * 0.012);
    float rough = (0.02 + 0.05 * frame.wind) * calm;
    rough *= 0.3 + 1.2 * fbm(p * 0.031 - along * time * 0.05);
    float2 slope = ripple(time, p, along, 7.3, 1.9) * 0.5 + ripple(time, p, normalize(along + across * 0.6), 3.1, 3.0);
    slope += ripple(time, p, normalize(along - across * 0.8), 1.3, 4.6) + ripple(time, p, across, 0.61, 6.4) * calm;
    float3 normal = normalize(float3(-slope.x * rough, 1.0, -slope.y * rough));
    float facing = max(dot(normal, view), 0.02);
    float fresnel = 0.022 + 0.978 * pow(1.0 - facing, 5.0);
    float roughness = 0.05 + 0.25 * (1.0 - calm);
    float shade = sunVisibility(frame, shadowMap, pixel, in.world, float3(0.0, 1.0, 0.0), dot(-toEye, float3(frame.forward)));
    float depth = max(in.uv.x, 0.0);
    float3 lit = lightColor * (shade * max(light.y, 0.0)) + frame.ambient[0].rgb;
    float3 body = mix(float3(0.02, 0.05, 0.045), float3(0.006, 0.018, 0.024), saturate(depth / 8.0)) * lit;
    float3 mirrored = reflect(-view, normal);
    mirrored.y = abs(mirrored.y);
    float thick = 1.0 - exp(-depth / max(view.y, 0.15) * 0.45);
    float alpha = saturate(fresnel + thick * (1.0 - fresnel));
    float3 color = body * (thick * (1.0 - fresnel)) + skyRadiance(skyMap, mirrored, 1.0 + roughness * 4.0) * fresnel;
    color += keySpecular(normal, view, light, float3(0.022), roughness) * lightColor * shade;
    color /= max(alpha, 1e-3);
    return finish(frame, pixel, applyFog(frame, skyMap, color, -view, away), alpha);
}
