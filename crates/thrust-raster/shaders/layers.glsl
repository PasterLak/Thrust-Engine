vec3 around(vec3 toward, float roughness, vec3 ground) {
    if (frame.backdrop.w != 0.0) return skyRadiance(toward, roughness * 5.0);
    vec3 sky = skyRadiance(vec3(toward.x, max(toward.y, 0.0), toward.z), roughness * 5.0);
    if (STUDIO) return sky;
    return mix(sky, ground, ramp(0.0, 0.15 + roughness, -toward.y));
}

float coatShare(float facing) {
    return surface.coat * (0.04 + 0.96 * pow(1.0 - saturate(facing), 5.0));
}

vec3 sheenTint(vec3 albedo) {
    return surface.sheen * mix(vec3(1.0), albedo / max(max(albedo.r, max(albedo.g, albedo.b)), 1e-3), 0.5);
}

float sheenShape(vec3 normal, vec3 view, vec3 toward) {
    float nl = saturate(dot(normal, toward));
    float nv = saturate(dot(normal, view));
    if (nl <= 0.0) return 0.0;
    float nh = saturate(dot(normal, normalize(view + toward)));
    return 4.857 * pow(max(1.0 - nh * nh, 0.0), 1.4285) / (8.0 * max(nl + nv - nl * nv, 1e-3));
}

float sheenShare(float facing) {
    float x = 1.0 - saturate(facing);
    return 0.0585 + x * (0.1411 + x * (1.0217 + x * (-1.6885 + x * 1.2475)));
}

vec3 groovesAlong(vec3 normal, vec3 worldPosition, vec2 uv) {
    vec2 uvX = dFdx(uv);
    vec2 uvY = dFdy(uv);
    vec3 along = dFdx(worldPosition) * uvY.y - dFdy(worldPosition) * uvX.y;
    along -= normal * dot(normal, along);
    float size = dot(along, along);
    if (size < 1e-24) along = cross(normal, abs(normal.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0));
    along = normalize(along);
    return surface.brushed < 0.0 ? cross(normal, along) : along;
}

vec2 groovedWidths(float roughness, float strength) {
    float a = max(roughness * roughness, 0.003);
    return max(vec2(a * (1.0 - strength), a * (1.0 + strength)), 0.002);
}

vec3 groovedSpecular(vec3 normal, vec3 along, vec3 view, vec3 toward, vec3 f0, vec2 a) {
    vec3 h = normalize(view + toward);
    float nl = saturate(dot(normal, toward));
    float nv = max(dot(normal, view), 1e-3);
    vec3 s = vec3(dot(h, along) / a.x, dot(h, cross(normal, along)) / a.y, dot(h, normal));
    float d = dot(s, s);
    float visibility = 0.25 / max(mix(2.0 * nl * nv, nl + nv, sqrt(a.x * a.y)) * 0.5, 1e-3);
    vec3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, h)), 5.0);
    return min(visibility / (a.x * a.y * d * d) * nl, 60.0) * fresnel;
}

vec3 groovedAround(vec3 normal, vec3 along, vec3 view, vec2 a, vec3 ground) {
    vec3 across = cross(normal, along);
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 6; i++) {
        float place = ((float(i) + 0.5) / 3.0 - 1.0) * 0.96;
        vec3 bent = normalize(normal + across * (a.y * place / sqrt(1.0 - place * place)));
        sum += around(reflect(-view, bent), sqrt(a.x) + 0.3, ground);
    }
    return sum / 6.0;
}
