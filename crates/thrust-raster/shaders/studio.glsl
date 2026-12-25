float climb(float value, float from, float to) {
    return saturate((value - from) / (to - from));
}

float pitShade(vec3 position) {
    vec3 away = position - frame.pitCenter;
    float width = length(away.xz);
    if (frame.pitGlow > 0.0) {
        float glow = (1.0 - climb(away.y, -6.4, 0.0)) * (1.0 - climb(width, 4.0, 10.0)) * 1.25;
        return pow(min(glow, 0.482 + (glow - 0.482) * 0.59), 2.2);
    }
    return pow(climb(away.y, -6.0, -3.0) * climb(width, 2.0, 13.0), 2.2) * 0.5;
}

vec3 addHaze(vec3 color, float height) {
    float share = 1.0 - exp(-max(height - frame.hazeHeight, 0.0) * frame.hazeDensity);
    return mix(color, pow(vec3(frame.hazeColor), vec3(2.2)), share);
}

vec3 beamLight(vec3 direction, float reach) {
    if (frame.beamRadius <= 0.0) return vec3(0.0);
    vec3 from = frame.eye - frame.beamBase;
    float a = max(dot(direction.xz, direction.xz), 1e-6);
    float b = dot(from.xz, direction.xz);
    float c = dot(from.xz, from.xz) - frame.beamRadius * frame.beamRadius;
    float inside = b * b - a * c;
    if (c <= 0.0 || inside <= 0.0) return vec3(0.0);
    float entry = (-b - sqrt(inside)) / a;
    float height = from.y + direction.y * entry;
    if (entry <= 0.0 || entry >= reach || height < 0.0 || height > frame.beamHeight) return vec3(0.0);
    vec2 side = (from.xz + direction.xz * entry) / frame.beamRadius;
    vec3 right = frame.right;
    vec3 forward = frame.forward;
    vec2 facing = normalize(vec2(dot(side, right.xz), -dot(side, forward.xz)));
    return frame.beamColor * pow(saturate(facing.y), 100.0);
}

vec4 finishStudio(vec3 color, vec3 direction, float reach) {
    vec3 shown = pow(saturate(color * frame.exposure), vec3(1.0 / 2.2)) + beamLight(direction, reach);
    float grain = hash21(pixel) - 0.5;
    return vec4(shown + grain / 255.0, 1.0);
}
