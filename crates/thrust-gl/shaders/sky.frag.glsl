in vec2 screenUv;

out vec4 picture;

void main() {
    vec2 ndc = screenUv * 2.0 - 1.0;
    vec3 direction = normalize(forward + right * (ndc.x * tanX) + up * (ndc.y * tanY));
    vec3 color = skyRadiance(direction, 0.0);
    float height = max(direction.y, 0.0);
    float veil = 0.0;
    if (height > 0.01) {
        vec2 p = direction.xz / (height + 0.12) * 1.6 - windHeading * time * 0.012;
        float body = fbm(p) * 0.7 + fbm(p * 3.1 + 7.0) * 0.3;
        veil = smoothstep(0.68 - cloudCover * 0.5, 0.84 - cloudCover * 0.45, body) * smoothstep(0.01, 0.12, height);
        vec3 bright = ambient[0].rgb * 1.35 + lightColor * (0.12 + 0.5 * pow(max(dot(direction, light), 0.0), 8.0)) * (1.0 - rain * 0.8);
        color = mix(color, mix(bright, ambient[0].rgb * 0.8, smoothstep(0.6, 1.0, body)), veil * 0.9);
    }
    float dark = smoothstep(0.05, -0.18, sun.y);
    if (dark > 0.0 && direction.y > 0.0) {
        vec2 grid = encodeSky(direction) * 420.0;
        vec2 cell = floor(grid);
        float seed = hash21(cell);
        if (seed > 0.985) {
            vec2 center = vec2(hash21(cell + 7.1), hash21(cell + 3.7)) * 0.6 + 0.2;
            float falloff = clamp(1.0 - length(grid - cell - center) * 3.5, 0.0, 1.0);
            color += falloff * falloff * (seed - 0.985) * 9.0 * dark * (1.0 - veil) * clamp(direction.y * 6.0, 0.0, 1.0);
        }
        float far = sqrt(max(2.0 - 2.0 * dot(direction, moon), 0.0));
        float disc = smoothstep(0.0158, 0.0147, far) * dark * (1.0 - veil);
        color = mix(color, vec3(0.80, 0.81, 0.78), disc);
        color += (exp(-far * 42.0) * 0.011 + exp(-far * 11.0) * 0.0022) * dark * vec3(0.75, 0.85, 1.0);
    }
    if (sun.y > -0.02) {
        color += smoothstep(0.99996, 0.99998, dot(direction, sun)) * lightColor * 60.0 * (1.0 - veil) * (1.0 - night);
    }
    picture = finish(applyFog(color, direction, 400.0, eye.y), 1.0);
}
