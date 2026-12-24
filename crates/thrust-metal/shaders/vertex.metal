struct Rows {
    float4 x;
    float4 y;
    float4 z;

    float3 point(float3 place) const {
        float4 whole = float4(place, 1.0);
        return float3(dot(x, whole), dot(y, whole), dot(z, whole));
    }

    float3 direction(float3 facing) const {
        return float3(dot(x.xyz, facing), dot(y.xyz, facing), dot(z.xyz, facing));
    }
};

struct Placed {
    float3 world;
    float3 facing;
    float2 uv;
    float2 origin;
};

static float3 decodeNormal(short2 packed) {
    float2 folded = max(float2(packed) / 32767.0, -1.0);
    float3 n = float3(folded, 1.0 - abs(folded.x) - abs(folded.y));
    float fold = max(-n.z, 0.0);
    n.x += n.x >= 0.0 ? -fold : fold;
    n.y += n.y >= 0.0 ? -fold : fold;
    return normalize(n);
}

static float gust(constant Frame& frame, float2 p) {
    float travel = dot(p, frame.windHeading);
    float aside = frame.windHeading.x * p.y - frame.windHeading.y * p.x;
    float wide = sin(travel * 0.06 - frame.time * 0.9) + sin(travel * 0.023 + aside * 0.027 - frame.time * 0.37);
    float quick = sin(travel * 0.45 - frame.time * 2.7 + sin(aside * 0.21)) * 0.35;
    return frame.wind * (0.55 + 0.3 * wide + quick);
}

static Rows sway(constant Frame& frame, Rows rows, float4 motion) {
    float2 root = float2(rows.x.w, rows.z.w);
    float seed = hash21(root * 1.7);
    float shrunk = 1.0 - frame.snow * motion.z;
    float lift = length(float3(rows.x.y, rows.y.y, rows.z.y)) * shrunk;
    float push = gust(frame, root + seed * 3.0) + frame.wind * 0.2 * sin(frame.time * (2.1 + seed) + seed * 40.0);
    float aside = frame.wind * 0.3 * sin(frame.time * (1.3 + seed * 0.6) + seed * 17.0);
    rows.x.y *= shrunk;
    rows.y.y *= shrunk;
    rows.z.y *= shrunk;
    float strength = motion.x * lift;
    rows.x.y += strength * (frame.windHeading.x * push - frame.windHeading.y * aside);
    rows.z.y += strength * (frame.windHeading.y * push + frame.windHeading.x * aside);
    return rows;
}

static float4 texel(texture2d<float, access::read> map, int index) {
    return map.read(uint2(index & 1023, index >> 10));
}

static void deform(constant Actor& actor, Influence influence, int vertexNumber, texture2d<float, access::read> bones,
                   texture2d<float, access::read> morphs, int first, int morphTexel, thread float3& place, thread float3& facing) {
    for (int i = 0; i < 4; i++) {
        float4 pair = texel(bones, morphTexel + i / 2);
        float2 morph = (i & 1) == 0 ? pair.xy : pair.zw;
        if (morph.y == 0.0) continue;
        int target = int(morph.x) - actor.morphs.z;
        if (target < 0 || target >= actor.morphs.w) continue;
        float4 delta = texel(morphs, actor.morphs.x + target * actor.morphs.y + vertexNumber);
        uint bits = as_type<uint>(delta.w);
        float3 turn = float3(uint3(bits, bits >> 10u, bits >> 20u) & 1023u) / 255.5 - 2.0;
        place += delta.xyz * morph.y;
        facing += turn * morph.y;
    }
    Rows rows = {float4(0.0), float4(0.0), float4(0.0)};
    for (int i = 0; i < 4; i++) {
        float weight = float(influence.weights[i]) / 65535.0;
        int bone = first + int(influence.joints[i]) * 3;
        rows.x += texel(bones, bone) * weight;
        rows.y += texel(bones, bone + 1) * weight;
        rows.z += texel(bones, bone + 2) * weight;
    }
    place = rows.point(place);
    facing = rows.direction(facing);
}

struct Inputs {
    constant Frame& frame [[buffer(0)]];
    const device Vertex* vertices [[buffer(1)]];
    const device uint* visible [[buffer(2)]];
    const device Influence* influences [[buffer(3), function_constant(SKINNED)]];
    constant Actor* actor [[buffer(4), function_constant(SKINNED)]];
    texture2d<float, access::read> instances [[texture(6)]];
    texture2d<float, access::read> bones [[texture(7), function_constant(SKINNED)]];
    texture2d<float, access::read> morphs [[texture(8), function_constant(SKINNED)]];
};

static Placed placed(Inputs in, uint vertexId, uint instanceId) {
    uint instance = in.visible[instanceId];
    uint2 spot = uint2((instance & 511u) * 4u, instance >> 9u);
    Rows rows = {in.instances.read(spot), in.instances.read(spot + uint2(1, 0)), in.instances.read(spot + uint2(2, 0))};
    float4 motion = in.instances.read(spot + uint2(3, 0));
    Vertex source = in.vertices[vertexId];
    float3 place = source.position;
    float3 facing = decodeNormal(source.normal);
    if (SKINNED) {
        uint number = vertexId - in.actor->firstVertex;
        Influence influence = in.influences[in.actor->influences + number];
        deform(*in.actor, influence, int(number), in.bones, in.morphs, int(motion.x), int(motion.y), place, facing);
    } else if (motion.w == 1.0) {
        rows = sway(in.frame, rows, motion);
    }
    float3 stretch = rows.x.xyz * rows.x.xyz + rows.y.xyz * rows.y.xyz + rows.z.xyz * rows.z.xyz;
    Placed out;
    out.world = rows.point(place);
    out.facing = rows.direction(facing / max(stretch, 1e-12));
    out.uv = source.uv;
    out.origin = float2(rows.x.w, rows.z.w);
    return out;
}

vertex MeshOut mesh_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    Placed spot = placed(in, vertexId, instanceId);
    MeshOut out;
    out.position = in.frame.viewProjection * float4(spot.world, 1.0);
    out.position.z = NEAR * (FAR - out.position.w) / (FAR - NEAR);
    out.uv = spot.uv;
    out.world = spot.world;
    out.normal = spot.facing;
    out.origin = spot.origin;
    return out;
}

vertex ShadowOut shadow_vertex(Inputs in, constant uint& cascade [[buffer(5)]], uint vertexId [[vertex_id]],
                               uint instanceId [[instance_id]]) {
    Placed spot = placed(in, vertexId, instanceId);
    ShadowOut out;
    out.position = in.frame.cascades[cascade] * float4(spot.world, 1.0);
    out.position.z = (out.position.z + out.position.w) * 0.5;
    out.uv = spot.uv;
    return out;
}

vertex ScreenOut screen_vertex(uint vertexId [[vertex_id]]) {
    ScreenOut out;
    out.corner = float2(vertexId == 1 ? 3.0 : -1.0, vertexId == 2 ? 3.0 : -1.0);
    out.position = float4(out.corner, 0.0, 1.0);
    return out;
}
