in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;

out vec4 picture;

vec2 ripple(vec2 p, vec2 heading, float span, float speed) {
    float phase = dot(p, heading) * 6.2831853 / span - time * speed;
    float seen = 1.0 - smoothstep(0.25, 0.6, fwidth(dot(p, heading)) / span);
    return heading * (seen * cos(phase + 1.7 * valueNoise(p / span * 0.7)));
}

void main() {
    vec3 toEye = eye - worldPosition;
    float away = length(toEye);
    vec3 view = toEye / away;
    vec2 p = worldPosition.xz;
    vec2 along = windHeading;
    vec2 across = vec2(-along.y, along.x);
    float calm = 1.0 / (1.0 + away * 0.012);
    float rough = (0.02 + 0.05 * wind) * calm;
    float gusts = 0.3 + 1.2 * fbm(p * 0.031 - along * time * 0.05);
    rough *= gusts;
    vec2 slope = ripple(p, along, 7.3, 1.9) * 0.5 + ripple(p, normalize(along + across * 0.6), 3.1, 3.0);
    slope += ripple(p, normalize(along - across * 0.8), 1.3, 4.6) + ripple(p, across, 0.61, 6.4) * calm;
    vec3 normal = normalize(vec3(-slope.x * rough, 1.0, -slope.y * rough));
    float facing = max(dot(normal, view), 0.02);
    float fresnel = 0.022 + 0.978 * pow(1.0 - facing, 5.0);
    float roughness = 0.05 + 0.25 * (1.0 - calm);
    float shade = sunVisibility(worldPosition, vec3(0.0, 1.0, 0.0), dot(-toEye, forward));
    float depth = max(surfaceUv.x, 0.0);
    vec3 lit = lightColor * (shade * max(light.y, 0.0)) + ambient[0].rgb;
    vec3 body = mix(vec3(0.02, 0.05, 0.045), vec3(0.006, 0.018, 0.024), clamp(depth / 8.0, 0.0, 1.0)) * lit;
    vec3 mirrored = reflect(-view, normal);
    mirrored.y = abs(mirrored.y);
    float thick = 1.0 - exp(-depth / max(view.y, 0.15) * 0.45);
    float alpha = clamp(fresnel + thick * (1.0 - fresnel), 0.0, 1.0);
    vec3 color = body * (thick * (1.0 - fresnel)) + skyRadiance(mirrored, 1.0 + roughness * 4.0) * fresnel;
    color += keySpecular(normal, view, light, vec3(0.022), roughness) * lightColor * shade;
    color /= max(alpha, 1e-3);
    picture = finish(applyFog(color, -view, away, eye.y), alpha);
}
