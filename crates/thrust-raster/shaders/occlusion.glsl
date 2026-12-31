HELD const float NEAR = 0.1;
HELD const float FAR = 6000.0;
HELD const float CONTACT = 0.9;
HELD const int CONTACT_RAYS = 12;

float depthOf(float code) {
    return 2.0 * NEAR * FAR / (FAR + NEAR - (code * 2.0 - 1.0) * (FAR - NEAR));
}

vec3 seenFrom(vec2 uv, float depth) {
    vec2 ndc = uv * 2.0 - 1.0;
    return (frame.axis + frame.right * (ndc.x * frame.tanX) + frame.up * (ndc.y * frame.tanY)) * depth;
}

vec3 spotAt(ivec2 spot, ivec2 last) {
    spot = clamp(spot, ivec2(0), last);
    return seenFrom((vec2(spot) + 0.5) / frame.size, depthOf(depthTexel(spot)));
}

vec3 packDepth(float depth) {
    float code = depth / (depth + 8.0) * 255.0;
    vec3 parts = vec3(floor(code), 0.0, 0.0);
    code = (code - parts.x) * 255.0;
    parts.y = floor(code);
    parts.z = floor((code - parts.y) * 255.0);
    return parts / 255.0;
}

float unpackDepth(vec3 parts) {
    float code = parts.x + parts.y / 255.0 + parts.z / 65025.0;
    return 8.0 * code / max(1.0 - code, 1e-4);
}

vec4 findContacts() {
    ivec2 last = ivec2(frame.size) - 1;
    ivec2 spot = min(ivec2(pixel) * 2, last);
    float code = depthTexel(spot);
    if (code >= 1.0) return vec4(1.0);
    float depth = depthOf(code);
    vec3 place = spotAt(spot, last);
    vec3 right = spotAt(spot + ivec2(1, 0), last) - place;
    vec3 left = place - spotAt(spot - ivec2(1, 0), last);
    vec3 above = spotAt(spot + ivec2(0, 1), last) - place;
    vec3 below = place - spotAt(spot - ivec2(0, 1), last);
    vec3 across = dot(right, right) < dot(left, left) ? right : left;
    vec3 along = dot(above, above) < dot(below, below) ? above : below;
    vec3 normal = normalize(cross(across, along));
    float wide = min(CONTACT * frame.size.y / (2.0 * frame.tanY * depth), frame.size.y * 0.2);
    if (wide < 2.0) return vec4(1.0, packDepth(depth));
    float turn = fract(52.9829189 * fract(dot(floor(pixel), vec2(0.06711056, 0.00583715)))) * 6.2831853;
    float sum = 0.0;
    for (int i = 0; i < CONTACT_RAYS; i++) {
        float part = (float(i) + 0.5) / float(CONTACT_RAYS);
        float angle = turn + float(i) * 2.3999632;
        ivec2 other = spot + ivec2(vec2(cos(angle), sin(angle)) * (part * wide));
        if (other.x < 0 || other.y < 0 || other.x > last.x || other.y > last.y) continue;
        vec3 way = spotAt(other, last) - place;
        float squared = dot(way, way);
        float near = saturate(1.0 - squared / (CONTACT * CONTACT));
        float raised = dot(way, normal) - 0.002 * depth;
        sum += near * saturate(raised / sqrt(squared + 1e-6) - 0.05);
    }
    return vec4(saturate(1.0 - sum * 2.6 / float(CONTACT_RAYS)), packDepth(depth));
}

vec4 smoothContacts() {
    ivec2 last = occlusionSize() - 1;
    ivec2 spot = ivec2(pixel);
    vec4 middle = occlusionTexel(spot);
    float depth = unpackDepth(middle.gba);
    float sum = 0.0;
    float whole = 0.0;
    for (int y = -2; y < 2; y++) {
        for (int x = -2; x < 2; x++) {
            vec4 other = occlusionTexel(clamp(spot + ivec2(x, y), ivec2(0), last));
            float share = saturate(1.0 - abs(unpackDepth(other.gba) - depth) / (depth * 0.04 + 0.02)) + 1e-4;
            sum += other.r * share;
            whole += share;
        }
    }
    return vec4(sum / whole, middle.gba);
}
