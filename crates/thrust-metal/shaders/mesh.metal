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
    float still [[flat]];
};

struct DepthOut {
    float4 position [[position, invariant]];
    float2 uv;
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
    texture2d<float, access::read> shelter [[texture(10)]];
    texturecube<float> probe [[texture(11)]];
    texture2d<float> mirror [[texture(12)]];
    depth2d_array<float> lampShadow [[texture(13)]];
    depth2d_array<float> farShade [[texture(14)]];
    texture2d<float, access::read> occlusion [[texture(15)]];
    sampler repeated [[sampler(0)]];
};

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
    uint instance = PAINTED ? instanceId : in.visible[instanceId];
    Place::Placed spot = place.placeVertex(instance, shape, joints);
    MeshOut out;
    out.position = float4(spot.world, 1.0);
    out.uv = source.uv;
    out.world = VEIL ? spot.eye : spot.world;
    out.normal = VEIL ? spot.local : spot.normal;
    out.origin = spot.origin;
    out.still = instance >> 31u == 0u ? 1.0 : 0.0;
    return out;
}

vertex MeshOut mesh_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut out = placed(in, vertexId, instanceId);
    out.position = seen(in.frame, out.position.xyz);
    return out;
}

template <typename Kind>
static Kind lit(MeshOut in, Maps maps, bool front) {
    return {maps.frame, upward(maps.frame, in.position), maps.sky, maps.shadow, maps.lamps, maps.cells, maps.shelter,
            maps.lampShadow, maps.farShade, maps.occlusion, maps.surface, maps.albedo, maps.repeated, front, maps.arm, maps.normal, maps.probe, maps.mirror};
}

fragment float4 surface_fragment(MeshOut in [[stage_in]], Maps maps, bool front [[front_facing]]) {
    Shading shading = lit<Shading>(in, maps, front);
    float4 picture = shading.shadeSurface(in.uv, in.world, in.normal, in.origin);
#ifdef MOTION_BLUR
    if (maps.frame.passing.x <= 0.0 && maps.frame.moved.w > 0.0) picture.a = in.still;
#endif
    return picture;
}
