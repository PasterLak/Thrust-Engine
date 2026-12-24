struct Vertex {
    packed_float3 position;
    packed_short2 normal;
    packed_float2 uv;
};

struct Influence {
    ushort4 joints;
    ushort4 weights;
};

struct Actor {
    int4 morphs;
    uint firstVertex;
    uint influences;
    uint padding[2];
};

struct MeshOut {
    float4 position [[position, invariant]];
    float2 uv;
    float3 world;
    float3 normal;
    float2 origin [[flat]];
};

struct DepthOut {
    float4 position [[position, invariant]];
    float2 uv;
};

struct ScreenOut {
    float4 position [[position]];
    float2 corner;
};

struct Inputs {
    constant Frame& frame [[buffer(0)]];
    const device Vertex* vertices [[buffer(1)]];
    const device uint* visible [[buffer(2)]];
    const device Influence* influences [[buffer(3)]];
    constant Actor* actor [[buffer(4), function_constant(SKINNED)]];
    texture2d<float, access::read> instances [[texture(6)]];
    texture2d<float, access::read> bones [[texture(7)]];
    texture2d<float, access::read> morphs [[texture(8)]];
};

struct Maps {
    constant Frame& frame [[buffer(0)]];
    constant Surface& surface [[buffer(6)]];
    constant Lamps& lamps [[buffer(7)]];
    texture2d<float> albedo [[texture(0)]];
    texture2d<float> arm [[texture(1)]];
    texture2d<float> normal [[texture(2)]];
    texture2d<float> sky [[texture(3)]];
    depth2d_array<float> shadow [[texture(4)]];
    texture2d<uint, access::read> cells [[texture(5)]];
    sampler repeated [[sampler(0)]];
};

static float2 upward(constant Frame& frame, float4 position) {
    return float2(position.x, frame.size.y - position.y);
}

static MeshOut placed(Inputs in, uint vertexId, uint instanceId) {
    Place place = {in.frame, in.instances, in.bones, in.morphs};
    Vertex source = in.vertices[vertexId];
    Place::Shape shape;
    shape.place = source.position;
    shape.facing = place.decodeNormal(max(float2(short2(source.normal)) / 32767.0, -1.0));
    Place::Joints joints = {};
    if (SKINNED) {
        joints.number = int(vertexId - in.actor->firstVertex);
        Influence influence = in.influences[in.actor->influences + uint(joints.number)];
        joints.bones = int4(influence.joints);
        joints.weights = float4(influence.weights) / 65535.0;
        joints.morphs = in.actor->morphs;
    }
    Place::Placed spot = place.placeVertex(in.visible[instanceId], shape, joints);
    MeshOut out;
    out.position = float4(0.0);
    out.uv = source.uv;
    out.world = spot.world;
    out.normal = spot.normal;
    out.origin = spot.origin;
    return out;
}

static float4 seen(constant Frame& frame, float3 world) {
    float4 position = frame.viewProjection * float4(world, 1.0);
    position.z = NEAR * (FAR - position.w) / (FAR - NEAR);
    return position;
}

vertex MeshOut mesh_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut out = placed(in, vertexId, instanceId);
    out.position = seen(in.frame, out.world);
    return out;
}

vertex DepthOut early_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    return {seen(in.frame, spot.world), spot.uv};
}

vertex DepthOut shadow_vertex(Inputs in, constant uint& cascade [[buffer(5)]], uint vertexId [[vertex_id]],
                              uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    float4 position = in.frame.cascades[cascade] * float4(spot.world, 1.0);
    position.z = (position.z + position.w) * 0.5;
    return {position, spot.uv};
}

vertex ScreenOut screen_vertex(uint vertexId [[vertex_id]]) {
    float2 corner = float2(vertexId == 1 ? 3.0 : -1.0, vertexId == 2 ? 3.0 : -1.0);
    return {float4(corner, 0.0, 1.0), corner};
}

fragment void hole_fragment(DepthOut in [[stage_in]], constant Surface& surface [[buffer(6)]],
                            texture2d<float> albedo [[texture(0)]], sampler repeated [[sampler(0)]]) {
    Holes holes = {surface, albedo, repeated};
    holes.cutHoles(in.uv);
}

fragment float4 surface_fragment(MeshOut in [[stage_in]], Maps maps) {
    Shading shading = {maps.frame, upward(maps.frame, in.position), maps.sky, maps.lamps, maps.shadow, maps.cells,
                       maps.surface, maps.albedo, maps.repeated, maps.arm, maps.normal};
    return shading.shadeSurface(in.uv, in.world, in.normal, in.origin);
}

fragment float4 water_fragment(MeshOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Lamps& lamps [[buffer(7)]],
                               texture2d<float> sky [[texture(3)]], depth2d_array<float> shadow [[texture(4)]],
                               texture2d<uint, access::read> cells [[texture(5)]]) {
    Water water = {frame, upward(frame, in.position), sky, lamps, shadow, cells};
    return water.shadeWater(in.uv, in.world);
}

fragment float4 sky_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d<float> skyMap [[texture(3)]]) {
    Sky sky = {frame, upward(frame, in.position), skyMap};
    return sky.shadeSky(in.corner);
}

fragment float4 copy_fragment(ScreenOut in [[stage_in]], constant float4& texel [[buffer(8)]], texture2d<float> source [[texture(9)]]) {
    Copy copy = {source};
    return copy.copyPicture(float2(in.corner.x * 0.5 + 0.5, 0.5 - in.corner.y * 0.5), texel.xy, texel.z);
}
