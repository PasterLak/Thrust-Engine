layout(location = 0) in vec3 position;
layout(location = 1) in vec2 normal;
layout(location = 2) in vec2 uv;
layout(location = 3) in uint instance;
#ifdef SKINNED
layout(location = 4) in uvec4 joints;
layout(location = 5) in vec4 weights;
uniform sampler2D boneMap;
uniform sampler2D morphMap;
uniform ivec4 morphs;
#endif

uniform sampler2D instanceMap;
#ifdef SHADOW
uniform int cascade;
#endif

out vec2 surfaceUv;
#ifndef SHADOW
out vec3 worldPosition;
out vec3 worldNormal;
flat out vec2 origin;
#endif

vec3 decodeNormal(vec2 folded) {
    vec3 n = vec3(folded, 1.0 - abs(folded.x) - abs(folded.y));
    float fold = max(-n.z, 0.0);
    n.xy += vec2(n.x >= 0.0 ? -fold : fold, n.y >= 0.0 ? -fold : fold);
    return normalize(n);
}

float gust(vec2 p) {
    float travel = dot(p, windHeading);
    float aside = windHeading.x * p.y - windHeading.y * p.x;
    float wide = sin(travel * 0.06 - time * 0.9) + sin(travel * 0.023 + aside * 0.027 - time * 0.37);
    float quick = sin(travel * 0.45 - time * 2.7 + sin(aside * 0.21)) * 0.35;
    return wind * (0.55 + 0.3 * wide + quick);
}

void sway(inout vec4 rows[3], vec4 motion) {
    vec2 root = vec2(rows[0].w, rows[2].w);
    float seed = hash21(root * 1.7);
    float shrunk = 1.0 - snow * motion.z;
    float lift = length(vec3(rows[0].y, rows[1].y, rows[2].y)) * shrunk;
    float push = gust(root + seed * 3.0) + wind * 0.2 * sin(time * (2.1 + seed) + seed * 40.0);
    float aside = wind * 0.3 * sin(time * (1.3 + seed * 0.6) + seed * 17.0);
    for (int row = 0; row < 3; row++) rows[row].y *= shrunk;
    float strength = motion.x * lift;
    rows[0].y += strength * (windHeading.x * push - windHeading.y * aside);
    rows[2].y += strength * (windHeading.y * push + windHeading.x * aside);
}

#ifdef SKINNED
vec4 bone(int texel) {
    return texelFetch(boneMap, ivec2(texel & 1023, texel >> 10), 0);
}

void deform(int first, int morphTexel, inout vec3 place, inout vec3 facing) {
    for (int i = 0; i < 4; i++) {
        vec4 pair = bone(morphTexel + i / 2);
        vec2 morph = (i & 1) == 0 ? pair.xy : pair.zw;
        if (morph.y == 0.0) continue;
        int target = int(morph.x) - morphs.z;
        if (target < 0 || target >= morphs.w) continue;
        int texel = morphs.x + target * morphs.y + gl_VertexID;
        vec4 delta = texelFetch(morphMap, ivec2(texel & 1023, texel >> 10), 0);
        uint bits = floatBitsToUint(delta.w);
        vec3 turn = vec3(uvec3(bits, bits >> 10u, bits >> 20u) & 1023u) / 255.5 - 2.0;
        place += delta.xyz * morph.y;
        facing += turn * morph.y;
    }
    vec4 rows[3];
    for (int row = 0; row < 3; row++) {
        rows[row] = vec4(0.0);
        for (int i = 0; i < 4; i++) rows[row] += bone(first + int(joints[i]) * 3 + row) * weights[i];
    }
    vec4 whole = vec4(place, 1.0);
    place = vec3(dot(rows[0], whole), dot(rows[1], whole), dot(rows[2], whole));
    facing = vec3(dot(rows[0].xyz, facing), dot(rows[1].xyz, facing), dot(rows[2].xyz, facing));
}
#endif

void main() {
    ivec2 spot = ivec2(int(instance & 511u) * 4, int(instance >> 9u));
    vec4 rows[3];
    for (int row = 0; row < 3; row++) rows[row] = texelFetch(instanceMap, spot + ivec2(row, 0), 0);
    vec4 motion = texelFetch(instanceMap, spot + ivec2(3, 0), 0);
    vec3 place = position;
    vec3 facing = decodeNormal(normal);
#ifdef SKINNED
    deform(int(motion.x), int(motion.y), place, facing);
#else
    if (motion.w == 1.0) sway(rows, motion);
#endif
    vec4 whole = vec4(place, 1.0);
    vec3 world = vec3(dot(rows[0], whole), dot(rows[1], whole), dot(rows[2], whole));
    surfaceUv = uv;
#ifdef SHADOW
    gl_Position = cascades[cascade] * vec4(world, 1.0);
#else
    worldPosition = world;
    vec3 stretch;
    stretch.x = rows[0].x * rows[0].x + rows[1].x * rows[1].x + rows[2].x * rows[2].x;
    stretch.y = rows[0].y * rows[0].y + rows[1].y * rows[1].y + rows[2].y * rows[2].y;
    stretch.z = rows[0].z * rows[0].z + rows[1].z * rows[1].z + rows[2].z * rows[2].z;
    facing /= max(stretch, 1e-12);
    worldNormal = vec3(dot(rows[0].xyz, facing), dot(rows[1].xyz, facing), dot(rows[2].xyz, facing));
    origin = vec2(rows[0].w, rows[2].w);
    gl_Position = viewProjection * vec4(world, 1.0);
#endif
}
