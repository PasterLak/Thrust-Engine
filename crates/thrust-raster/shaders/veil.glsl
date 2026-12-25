float portalPattern(vec2 uv) {
    vec2 away = uv - 0.5;
    vec2 polar = vec2(length(away) * 2.0, atan(away.y, away.x) / 6.2831853);
    float time = frame.time * 0.399;
    float first = albedoTexelAt(polar + time * vec2(1.0, -0.3), 1.0).r;
    float second = albedoTexelAt(polar + time * vec2(1.0, 0.2), 1.0).r;
    return mix(pow(first, 0.4545), pow(second, 0.4545), 0.2);
}

vec4 shadePortal(vec2 uv, vec3 along) {
    float edge = saturate((0.5 - length(uv - 0.5)) * 4.718);
    float alpha = mix(portalPattern(uv) * edge, edge, edge);
    float reach = saturate(length(uv - 0.5));
    vec2 slant = normalize(along).xy * vec2(-1.0, 1.0);
    uv += slant * ((-1.4 * reach - 0.7) * 0.5 * (1.0 - reach));
    float pattern = portalPattern(uv);
    vec3 bright = surface.tint / max(1.0 - pattern, 0.02);
    vec3 dark = surface.tint * pattern;
    float share = 0.899 * (1.0 - saturate(length(uv - 0.5))) * 1.5;
    return vec4(saturate(mix(bright, dark, share) * surface.emissive) * alpha, alpha);
}

vec4 shadeVeil(vec2 uv, vec3 eye, vec3 place) {
    vec3 along = place - eye;
    if ((surface.flags & PORTAL) != 0u) return shadePortal(uv, along);
    if (!frontFacing) discard;
    vec3 nearest = eye - along * (dot(eye, along) / dot(along, along));
    float cover = 1.0 - min(length(nearest) * 1.7321, 1.0);
    cover *= cover * surface.emissive;
    bool hidden = (surface.flags & INK) != 0u && frame.pitGlow <= 0.0;
    vec3 paint = hidden ? vec3(0.0) : vec3(surface.tint);
    return vec4(paint * cover, (surface.flags & GLOW) != 0u ? 0.0 : cover);
}
