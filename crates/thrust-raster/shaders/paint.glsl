vec4 shadePaint(vec4 right, vec4 up, vec4 front, float opacity, vec3 worldPosition, vec3 worldNormal, vec2 origin) {
    vec4 place = vec4(worldPosition, 1.0);
    vec3 local = vec3(dot(right, place), dot(up, place), dot(front, place));
    vec2 uv = vec2(local.x + 0.5, 0.5 - local.y);
    float cover = albedoTexel(uv).a * opacity;
    cover *= ramp(0.15, 0.4, abs(dot(normalize(worldNormal), normalize(front.xyz))));
    vec4 color = shadeSurface(uv / surface.uvScale, worldPosition, worldNormal, origin);
    if (max(max(abs(local.x), abs(local.y)), abs(local.z)) > 0.5) discard;
    return vec4(color.rgb, cover);
}
