struct Rows {
    vec4 x;
    vec4 y;
    vec4 z;
};

struct Shape {
    vec3 place;
    vec3 facing;
};

struct Joints {
    ivec4 bones;
    vec4 weights;
    ivec4 morphs;
    int number;
};

struct Placed {
    vec3 world;
    vec3 normal;
    vec2 origin;
    vec3 local;
    vec3 eye;
};

vec3 through(Rows rows, vec4 value) {
    return vec3(dot(rows.x, value), dot(rows.y, value), dot(rows.z, value));
}

vec3 decodeNormal(vec2 folded) {
    vec3 n = vec3(folded, 1.0 - abs(folded.x) - abs(folded.y));
    float fold = max(-n.z, 0.0);
    n.x += n.x >= 0.0 ? -fold : fold;
    n.y += n.y >= 0.0 ? -fold : fold;
    return normalize(n);
}

vec2 rooted(vec2 root) {
    return floor((root + frame.anchor.xz) * 16.0 + 0.5) / 16.0;
}

float gust(vec2 p) {
    float travel = dot(p, frame.windHeading);
    float aside = frame.windHeading.x * p.y - frame.windHeading.y * p.x;
    float wide = sin(travel * 0.06 - frame.time * 0.9) + sin(travel * 0.023 + aside * 0.027 - frame.time * 0.37);
    float quick = sin(travel * 0.45 - frame.time * 2.7 + sin(aside * 0.21)) * 0.35;
    return frame.wind * (0.55 + 0.3 * wide + quick);
}

Rows sway(Rows rows, vec4 motion) {
    vec2 heading = frame.windHeading;
    vec2 root = vec2(rows.x.w, rows.z.w);
    float seed = hash21(rooted(root) * 1.7);
    float shrunk = 1.0 - frame.snow * motion.z;
    float lift = length(vec3(rows.x.y, rows.y.y, rows.z.y)) * shrunk;
    float push = gust(root + frame.anchor.xz + seed * 3.0) + frame.wind * 0.2 * sin(frame.time * (2.1 + seed) + seed * 40.0);
    float aside = frame.wind * 0.3 * sin(frame.time * (1.3 + seed * 0.6) + seed * 17.0);
    float strength = motion.x * lift;
    rows.x.y = rows.x.y * shrunk + strength * (heading.x * push - heading.y * aside);
    rows.y.y *= shrunk;
    rows.z.y = rows.z.y * shrunk + strength * (heading.y * push + heading.x * aside);
    return rows;
}

Shape deform(Shape shape, Joints joints, int first, int morphStart) {
    for (int i = 0; i < 4; i++) {
        vec4 pair = boneTexel(morphStart + i / 2);
        vec2 morph = (i & 1) == 0 ? pair.xy : pair.zw;
        if (morph.y == 0.0) continue;
        int target = int(morph.x) - joints.morphs.z;
        if (target < 0 || target >= joints.morphs.w) continue;
        vec4 delta = morphTexel(joints.morphs.x + target * joints.morphs.y + joints.number);
        uint bits = floatBitsToUint(delta.w);
        vec3 turn = vec3(uvec3(bits, bits >> 10u, bits >> 20u) & 1023u) / 255.5 - 2.0;
        shape.place += delta.xyz * morph.y;
        shape.facing += turn * morph.y;
    }
    Rows rows;
    rows.x = vec4(0.0);
    rows.y = vec4(0.0);
    rows.z = vec4(0.0);
    for (int i = 0; i < 4; i++) {
        int bone = first + joints.bones[i] * 3;
        rows.x += boneTexel(bone) * joints.weights[i];
        rows.y += boneTexel(bone + 1) * joints.weights[i];
        rows.z += boneTexel(bone + 2) * joints.weights[i];
    }
    shape.place = through(rows, vec4(shape.place, 1.0));
    shape.facing = through(rows, vec4(shape.facing, 0.0));
    return shape;
}

Rows drift(Rows rows, vec4 motion) {
    float age = fract(frame.time / motion.y + motion.x);
    float size = max(ramp(0.0, 0.7, age) * (1.0 - ramp(0.85, 1.0, age)), 0.01);
    float turn = frame.time * motion.z * (0.4 + fract(motion.x * 37.0));
    float wander = motion.w - 2.0;
    vec3 origin = vec3(rows.x.w, rows.y.w, rows.z.w);
    float aside = sin(frame.time * 0.21 + motion.x * 71.0) * wander;
    float rise = sin(frame.time * 0.19 + motion.x * 91.0) * wander;
    float ahead = sin(frame.time * 0.17 + motion.x * 53.0) * wander;
    rows.x = vec4(rows.x.xyz * size, origin.x * cos(turn) - origin.z * sin(turn) + aside);
    rows.y = vec4(rows.y.xyz * size, origin.y + rise);
    rows.z = vec4(rows.z.xyz * size, origin.x * sin(turn) + origin.z * cos(turn) + ahead);
    return rows;
}

Placed placeVertex(uint number, Shape shape, Joints joints) {
    uint instance = number & 0x7FFFFFFFu;
    ivec2 spot = ivec2(int(instance & 511u) * 4, int(instance >> 9u));
    Rows rows;
    rows.x = instanceTexel(spot);
    rows.y = instanceTexel(spot + ivec2(1, 0));
    rows.z = instanceTexel(spot + ivec2(2, 0));
    vec4 motion = instanceTexel(spot + ivec2(3, 0));
    if (SKINNED) {
        shape = deform(shape, joints, int(motion.x), int(motion.y));
    } else if (motion.w == 1.0) {
        rows = sway(rows, motion);
    } else if (VEIL && motion.w >= 2.0) {
        rows = drift(rows, motion);
    }
    vec3 stretch = rows.x.xyz * rows.x.xyz + rows.y.xyz * rows.y.xyz + rows.z.xyz * rows.z.xyz;
    vec3 facing = shape.facing / max(stretch, vec3(1e-12));
    Placed placed;
    placed.world = through(rows, vec4(shape.place, 1.0));
    placed.normal = through(rows, vec4(facing, 0.0));
    placed.origin = rooted(vec2(rows.x.w, rows.z.w));
    vec3 toEye = frame.eye - vec3(rows.x.w, rows.y.w, rows.z.w);
    placed.local = shape.place;
    placed.eye = (rows.x.xyz * toEye.x + rows.y.xyz * toEye.y + rows.z.xyz * toEye.z) / max(stretch, vec3(1e-12));
    return placed;
}
