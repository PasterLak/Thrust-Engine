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

struct SpeckOut {
    float4 position [[position]];
    float2 corner;
    float3 glowing;
    float3 lighted;
    float opacity;
    int form [[flat]];
};

struct Speck {
    float4 birth;
    float4 thrown;
    float4 lit;
    float4 sort;
};

struct SoilVertex {
    short4 place;
    short4 slide;
    short4 normals;
    ushort4 look;
};

struct SoilOut {
    float4 position [[position]];
    float3 world;
    float3 normal;
    float4 look;
};

struct Lens {
    float4x4 matrix;
    int cascade;
};

struct Paint {
    float4 rows[3];
    float opacity;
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
    Place::Placed spot = place.placeVertex(PAINTED ? instanceId : in.visible[instanceId], shape, joints);
    MeshOut out;
    out.position = float4(spot.world, 1.0);
    out.uv = source.uv;
    out.world = VEIL ? spot.eye : spot.world;
    out.normal = VEIL ? spot.local : spot.normal;
    out.origin = spot.origin;
    return out;
}

static float4 reversed(constant Frame& frame, float4 position) {
    float exact = NEAR * (FAR - position.w) / (FAR - NEAR);
    position.z = frame.passing.x > 0.0 ? (position.w - position.z) * 0.5 : exact;
    return position;
}

static float4 seen(constant Frame& frame, float4 world) {
    return reversed(frame, frame.viewProjection * world);
}

vertex MeshOut mesh_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut out = placed(in, vertexId, instanceId);
    out.position = seen(in.frame, out.position);
    return out;
}

vertex DepthOut early_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    return {seen(in.frame, spot.position), spot.uv};
}

vertex DepthOut shadow_vertex(Inputs in, constant Lens& lens [[buffer(5)]], uint vertexId [[vertex_id]],
                              uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    float4x4 matrix = lens.matrix;
    if (lens.cascade >= 0) matrix = in.frame.cascades[lens.cascade];
    float4 position = matrix * spot.position;
    position.z = (position.z + position.w) * 0.5;
    return {position, spot.uv};
}

vertex ScreenOut screen_vertex(uint vertexId [[vertex_id]]) {
    float2 corner = float2(vertexId == 1 ? 3.0 : -1.0, vertexId == 2 ? 3.0 : -1.0);
    return {float4(corner, 0.0, 1.0), corner};
}

fragment void hole_fragment(DepthOut in [[stage_in]], constant Surface& surface [[buffer(6)]],
                            texture2d<float> albedo [[texture(0)]], sampler repeated [[sampler(0)]]) {
    Holes holes = {surface, albedo, repeated, true};
    holes.cutHoles(in.uv);
}

template <typename Kind>
static Kind lit(MeshOut in, Maps maps, bool front) {
    return {maps.frame, upward(maps.frame, in.position), maps.sky, maps.lamps, maps.shadow, maps.cells, maps.shelter,
            maps.lampShadow, maps.surface, maps.albedo, maps.repeated, front, maps.arm, maps.normal, maps.probe, maps.mirror};
}

fragment float4 surface_fragment(MeshOut in [[stage_in]], Maps maps, bool front [[front_facing]]) {
    Shading shading = lit<Shading>(in, maps, front);
    return shading.shadeSurface(in.uv, in.world, in.normal, in.origin);
}

fragment float4 paint_fragment(MeshOut in [[stage_in]], Maps maps, constant Paint& paint [[buffer(9)]], bool front [[front_facing]]) {
    Shading shading = lit<Shading>(in, maps, front);
    return shading.shadePaint(paint.rows[0], paint.rows[1], paint.rows[2], paint.opacity, in.world, in.normal, in.origin);
}

fragment float4 tint_fragment(MeshOut in [[stage_in]], Maps maps, bool front [[front_facing]]) {
    Glass glass = lit<Glass>(in, maps, front);
    return glass.shadeTint(in.world, in.normal);
}

fragment float4 glass_fragment(MeshOut in [[stage_in]], Maps maps, bool front [[front_facing]]) {
    Glass glass = lit<Glass>(in, maps, front);
    return glass.shadeGlass(in.world, in.normal);
}

fragment float4 veil_fragment(MeshOut in [[stage_in]], Maps maps, bool front [[front_facing]]) {
    Veil veil = {maps.frame, upward(maps.frame, in.position), maps.sky, maps.surface, maps.albedo, maps.repeated, front};
    return veil.shadeVeil(in.uv, in.world, in.normal);
}

fragment float4 water_fragment(MeshOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Lamps& lamps [[buffer(7)]],
                               texture2d<float> sky [[texture(3)]], depth2d_array<float> shadow [[texture(4)]],
                               texture2d<uint, access::read> cells [[texture(5)]],
                               texture2d<float, access::read> shelter [[texture(10)]],
                               depth2d_array<float> lampShadow [[texture(13)]]) {
    Water water = {frame, upward(frame, in.position), sky, lamps, shadow, cells, shelter, lampShadow};
    return water.shadeWater(in.uv, in.world);
}

fragment float4 sky_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]],
                             constant Globes& globes [[buffer(13)]], texture2d<float> skyMap [[texture(3)]]) {
    Sky sky = {frame, upward(frame, in.position), skyMap, globes};
    return sky.shadeSky(in.corner);
}

fragment float4 copy_fragment(ScreenOut in [[stage_in]], constant float4& texel [[buffer(8)]], texture2d<float> source [[texture(9)]]) {
    Copy copy = {source};
    return copy.copyPicture(float2(in.corner.x * 0.5 + 0.5, 0.5 - in.corner.y * 0.5), texel.xy, texel.z);
}

fragment float4 overlay_fragment(ScreenOut in [[stage_in]], texture2d<float> source [[texture(9)]]) {
    Copy copy = {source};
    return copy.overlayTexel(in.corner * 0.5 + 0.5);
}

vertex ScreenOut board_vertex(uint vertexId [[vertex_id]], constant Frame& frame [[buffer(0)]], constant float4x4& board [[buffer(11)]]) {
    float2 corner = float2(vertexId & 1, vertexId >> 1);
    return {reversed(frame, board * float4(corner - 0.5, 0.0, 1.0)), corner};
}

fragment float4 board_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant float4& texel [[buffer(8)]],
                               texture2d<float> source [[texture(9)]]) {
    Board board = {frame, source};
    return board.shadeBoard(in.corner, texel.x);
}

vertex SpeckOut speck_vertex(uint vertexId [[vertex_id]], uint instanceId [[instance_id]], constant Frame& frame [[buffer(0)]],
                             constant Kinds& kinds [[buffer(10)]], const device Speck* specks [[buffer(12)]]) {
    Speck speck = specks[instanceId];
    float2 corner = float2(vertexId & 1, vertexId >> 1) * 2.0 - 1.0;
    Flight flight = {frame, kinds};
    Flight::Flown flown = flight.fly(speck.birth, speck.thrown, speck.lit, speck.sort, corner);
    float4 position = flown.shown ? seen(frame, float4(flown.world, 1.0)) : float4(0.0, 0.0, 2.0, 1.0);
    return {position, corner, flown.glowing, flown.lighted, flown.opacity, flown.form};
}

fragment float4 speck_fragment(SpeckOut in [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d<float> sky [[texture(3)]]) {
    Specks specks = {frame, upward(frame, in.position), sky};
    return specks.shadeSpeck(in.corner, in.glowing, in.lighted, in.opacity, in.form);
}

static float4 signedPart(short4 value) {
    return max(float4(value) / 32767.0, -1.0);
}

vertex SoilOut soil_vertex(uint vertexId [[vertex_id]], constant Frame& frame [[buffer(0)]], constant Lens& lens [[buffer(5)]],
                           constant Paint& patch [[buffer(9)]], const device SoilVertex* vertices [[buffer(12)]]) {
    SoilVertex source = vertices[vertexId];
    Place place = {frame};
    Place::Laid laid = place.layPatch(patch.rows[0], patch.rows[1], patch.rows[2].x, signedPart(source.place).xyz,
                                      signedPart(source.slide).xyz, signedPart(source.normals));
    float4 position = lens.matrix * float4(laid.world, 1.0);
    if (lens.cascade < 0) position = reversed(frame, position);
    return {position, laid.world, laid.normal, float4(source.look) / 65535.0};
}

fragment float4 soil_fragment(SoilOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Lamps& lamps [[buffer(7)]],
                              constant Globes& globes [[buffer(13)]], texture2d<float> sky [[texture(3)]],
                              depth2d_array<float> shadow [[texture(4)]], texture2d<uint, access::read> cells [[texture(5)]],
                              texture2d<float, access::read> shelter [[texture(10)]], depth2d_array<float> lampShadow [[texture(13)]]) {
    Soil soil = {frame, upward(frame, in.position), sky, lamps, shadow, cells, shelter, lampShadow, globes};
    return soil.shadeGround(in.world, in.normal, in.look);
}
