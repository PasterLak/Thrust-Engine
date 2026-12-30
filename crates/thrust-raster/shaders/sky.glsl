vec4 shadeSky(vec2 ndc) {
    vec3 direction = normalize(frame.axis + frame.right * (ndc.x * frame.tanX) + frame.up * (ndc.y * frame.tanY));
    vec3 color = skyRadiance(direction, 0.0);
    if (STUDIO) return finishStudio(color, direction, 1e9);
    seenAway = 100000.0;
    if (frame.backdrop.w < 0.0) return finish(color, 1.0);
    if (frame.backdrop.w > 0.0) {
#ifdef SHAFTS
        if (frame.looks.y > 0.0) color = addShafts(color, direction, 400.0);
#endif
        return finish(color, 1.0);
    }
    float height = max(direction.y, 0.0);
    float veil = 0.0;
    if (height > 0.01) {
        vec2 p = direction.xz / (height + 0.12) * 1.6 - frame.windHeading * frame.time * 0.012;
        float body = fbm(p) * 0.7 + fbm(p * 3.1 + 7.0) * 0.3;
        veil = ramp(0.68 - frame.cloudCover * 0.5, 0.84 - frame.cloudCover * 0.45, body) * ramp(0.01, 0.12, height) * frame.space.y;
        vec3 bright = frame.ambient[0].rgb * 1.35 + frame.lightColor * (0.12 + 0.5 * pow(max(dot(direction, frame.light), 0.0), 8.0)) * (1.0 - frame.rain * 0.8);
        color = mix(color, mix(bright, frame.ambient[0].rgb * 0.8, ramp(0.6, 1.0, body)), veil * 0.9);
    }
    vec4 far = vec4(0.0);
#ifdef GLOBES
    if (frame.space.x > 0.0) far = globesAlong(direction) * (1.0 - veil);
    color *= 1.0 - far.a;
#endif
    float vacuum = 1.0 - frame.space.y;
    float dark = max(ramp(0.05, -0.18, frame.sun.y), vacuum) * (1.0 - far.a);
    if (dark > 0.0 && (direction.y > 0.0 || vacuum > 0.0)) {
        vec2 grid = encodeSky(vec3(direction.x, abs(direction.y), direction.z)) * 420.0 + (direction.y < 0.0 ? 500.0 : 0.0);
        vec2 cell = floor(grid);
        float seed = hash21(cell);
        if (seed > 0.985) {
            vec2 center = vec2(hash21(cell + 7.1), hash21(cell + 3.7)) * 0.6 + 0.2;
            float falloff = saturate(1.0 - length(grid - cell - center) * 3.5);
            color += falloff * falloff * (seed - 0.985) * 9.0 * dark * (1.0 - veil) * mix(saturate(direction.y * 6.0), 30.0, vacuum);
        }
        float gap = sqrt(max(2.0 - 2.0 * dot(direction, frame.moon), 0.0));
        float disc = ramp(0.0158, 0.0147, gap) * dark * (1.0 - veil) * (1.0 - frame.space.z);
        color = mix(color, vec3(0.80, 0.81, 0.78), disc);
        color += (exp(-gap * 42.0) * 0.011 + exp(-gap * 11.0) * 0.0022) * dark * (1.0 - frame.space.z) * vec3(0.75, 0.85, 1.0);
    }
    color += far.rgb;
    if (frame.sun.y > -0.02 && frame.space.z == 0.0) {
        color += ramp(0.99996, 0.99998, dot(direction, frame.sun)) * frame.lightColor * 60.0 * (1.0 - veil) * (1.0 - frame.night);
    }
    return finish(applyFog(color, direction, 400.0, frame.eye.y), 1.0);
}
