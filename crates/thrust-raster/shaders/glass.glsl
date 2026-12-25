float glassCurve(vec3 position, vec3 normal) {
    return length(fwidth(normal)) / max(length(fwidth(position)), 1e-6);
}

float glassShare(float facing) {
    float f0 = (surface.coat - 1.0) / (surface.coat + 1.0);
    f0 *= f0;
    return f0 + (1.0 - f0) * pow(1.0 - saturate(facing), 5.0);
}

float glassBends(float curve) {
    if (!REFLECTIONS || frame.passing.y <= 0.0) return 0.0;
    return max(ramp(1.0, 3.0, curve), ramp(0.02, 0.15, surface.roughnessScale));
}

vec4 shadeTint(vec3 worldPosition, vec3 worldNormal) {
    vec3 view = normalize(frame.eye - worldPosition);
    vec3 normal = normalize(worldNormal);
    float bent = glassBends(glassCurve(worldPosition, normal));
    float share = glassShare(abs(dot(normal, view)));
    vec3 tint = pow(max(vec3(surface.tint), 0.001), vec3(0.2273));
    float milky = 1.0 - 0.5 * saturate(surface.roughnessScale * 2.0);
    return vec4(tint * (1.0 - share * 0.5) * milky * (1.0 - bent), 1.0);
}

vec4 shadeGlass(vec3 worldPosition, vec3 worldNormal) {
    vec3 toEye = frame.eye - worldPosition;
    float away = length(toEye);
    vec3 view = toEye / away;
    vec3 normal = normalize(worldNormal);
    float curve = glassCurve(worldPosition, normal);
    bool behind = dot(normal, view) < 0.0;
    if (behind) normal = -normal;
    float depth = dot(-toEye, frame.forward);
    float roughness = clamp(surface.roughnessScale, 0.04, 1.0);
    float exposed = openness(worldPosition, normal);
    vec3 lamped = lampLight(worldPosition, normal, depth, false);
    indirectLight(worldPosition, normal, normal, exposed);
    exposed = opened;
    vec3 ground = vec3(0.10, 0.11, 0.07) * (frame.lightColor * max(frame.light.y, 0.0) + frame.ambient[0].rgb);
    float share = glassShare(dot(normal, view));
    turnSpread = curve * length(fwidth(worldPosition)) * 2.0;
    vec3 color = surroundings(worldPosition, reflect(-view, normal), roughness, ground, exposed) * share;
    float shade = sunVisibility(worldPosition, normal, depth);
    color += keySpecular(normal, view, frame.light, vec3(0.04), roughness) * frame.lightColor * shade;
    if (behind) return finish(color * 0.5, 1.0);
    float bent = glassBends(curve);
    if (bent > 0.0) {
        vec3 from = worldPosition;
        vec3 toward = -view;
        if (curve > 1.5) {
            float radius = 1.0 / curve;
            vec3 inside = refract(-view, normal, 1.0 / surface.coat);
            from = worldPosition + inside * (-2.0 * radius * dot(inside, normal));
            vec3 outward = normalize(from - worldPosition + normal * radius);
            toward = refract(inside, -outward, surface.coat);
            if (dot(toward, toward) < 0.5) toward = inside;
        }
        vec3 through = surroundings(from, toward, roughness, ground, exposed);
        through = mix(through, lamped + bounced, saturate(roughness * 0.6));
        color += through * vec3(surface.tint) * ((1.0 - share) * bent);
    } else {
        color += (lamped + bounced) * vec3(surface.tint) * (0.3 * saturate(surface.roughnessScale * 2.0));
    }
    return finish(color, 1.0);
}
