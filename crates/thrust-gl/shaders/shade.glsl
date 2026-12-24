uniform sampler2D skyMap;

vec2 encodeSky(vec3 d) {
    d.y = max(d.y, 0.0);
    vec2 p = d.xz / (abs(d.x) + d.y + abs(d.z));
    return vec2(p.x + p.y, p.x - p.y) * 0.5 + 0.5;
}

vec3 skyRadiance(vec3 direction, float lod) {
    vec3 sky = textureLod(skyMap, encodeSky(direction), lod).rgb;
    float below = clamp(-direction.y * 6.0, 0.0, 1.0);
    return mix(sky, sky * vec3(0.30, 0.28, 0.24), below);
}

vec3 agx(vec3 color) {
    color = vec3(dot(color, vec3(0.842479, 0.0784336, 0.0792237)), dot(color, vec3(0.0423283, 0.878468, 0.0791661)),
                 dot(color, vec3(0.0423757, 0.0784336, 0.879142)));
    color = clamp((log2(max(color, 1e-10)) + 12.47393) / 16.5, 0.0, 1.0);
    vec3 x2 = color * color;
    vec3 x4 = x2 * x2;
    color = 15.5 * x4 * x2 - 40.14 * x4 * color + 31.96 * x4 - 6.868 * x2 * color + 0.4298 * x2 + 0.1191 * color - 0.00232;
    float grey = luminance(color);
    color = pow(max(color, 0.0), vec3(1.42)) * 1.13;
    color = grey + 1.36 * (color - grey);
    color = vec3(dot(color, vec3(1.19688, -0.0980209, -0.0990297)), dot(color, vec3(-0.0528969, 1.1519, -0.0989612)),
                 dot(color, vec3(-0.0529716, -0.0980434, 1.15107)));
    return clamp(color, 0.0, 1.0);
}

vec3 applyFog(vec3 color, vec3 direction, float away, float height) {
    float density = 0.00047 + mist * 0.00035 + rain * 0.0057 + snowfall * 0.0056;
    float slope = abs(direction.y) < 1e-3 ? 1e-3 : direction.y;
    float rise = clamp(away * slope / 7.0, -20.0, 20.0);
    float low = mist * 0.009 * exp(-max(height, 0.0) / 7.0) * (1.0 - exp(-rise)) / slope * 7.0;
    float amount = 1.0 - exp(-away * density - clamp(low, 0.0, 20.0));
    vec3 bent = normalize(vec3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return mix(color, skyRadiance(bent, 3.0), amount);
}

vec4 finish(vec3 color, float alpha) {
    vec2 centered = gl_FragCoord.xy / size - 0.5;
    color *= 1.0 - dot(centered, centered) * 0.45;
    float grain = hash21(gl_FragCoord.xy) - 0.5;
    return vec4(agx(color * exposure) + grain / 255.0, alpha);
}

vec3 environmentScale(vec3 f0, float roughness, float facing) {
    vec4 r = roughness * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    vec2 ab = vec2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

vec3 keySpecular(vec3 normal, vec3 view, vec3 toward, vec3 f0, float roughness) {
    vec3 h = normalize(view + toward);
    float nl = clamp(dot(normal, toward), 0.0, 1.0);
    float nv = max(dot(normal, view), 1e-3);
    float nh = clamp(dot(normal, h), 0.0, 1.0);
    float a = max(roughness * roughness, 0.003);
    float a2 = a * a;
    float d = nh * nh * (a2 - 1.0) + 1.0;
    float distribution = a2 / max(d * d, 1e-9);
    float visibility = 0.25 / max(mix(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    vec3 fresnel = f0 + (1.0 - f0) * pow(1.0 - clamp(dot(view, h), 0.0, 1.0), 5.0);
    return min(distribution * visibility * nl, 60.0) * fresnel;
}
