struct ScreenOut {
    float4 position [[position]];
    float2 corner;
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

struct Paint {
    float4 rows[3];
    float opacity;
};

vertex DepthOut early_vertex(Inputs in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    return {seen(in.frame, spot.position.xyz), spot.uv};
}

vertex DepthOut shadow_vertex(Inputs in, constant Lens& lens [[buffer(5)]], uint vertexId [[vertex_id]],
                              uint instanceId [[instance_id]]) {
    MeshOut spot = placed(in, vertexId, instanceId);
    return {shadowed(in.frame, lens, spot.position.xyz), spot.uv};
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
                               depth2d_array<float> lampShadow [[texture(13)]], depth2d_array<float> farShade [[texture(14)]],
                               texture2d<float, access::read> occlusion [[texture(15)]]) {
    Water water = {frame, upward(frame, in.position), sky, shadow, lamps, cells, shelter, lampShadow, farShade, occlusion};
    return water.shadeWater(in.uv, in.world);
}

fragment float4 sky_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]],
                             constant Globes& globes [[buffer(12)]], texture2d<float> skyMap [[texture(3)]],
                             depth2d_array<float> shadow [[texture(4)]]) {
    Sky sky = {frame, upward(frame, in.position), skyMap, shadow, globes};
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

vertex ScreenOut board_vertex(uint vertexId [[vertex_id]], constant Frame& frame [[buffer(0)]], constant float4x4& board [[buffer(10)]]) {
    float2 corner = float2(vertexId & 1, vertexId >> 1);
    return {reversed(frame, board * float4(corner - 0.5, 0.0, 1.0)), corner};
}

fragment float4 board_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant float4& texel [[buffer(8)]],
                               texture2d<float> source [[texture(9)]]) {
    Board board = {frame, source};
    return board.shadeBoard(in.corner, texel.x);
}

fragment float4 finish_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant float4& texel [[buffer(8)]],
                                texture2d<float> source [[texture(9)]], depth2d<float, access::read> depth [[texture(16)]]) {
    Finish finish = {frame, float2(in.position.x, texel.w - in.position.y), source, depth};
    return finish.finishPicture(in.corner * 0.5 + 0.5, texel.xy, texel.z);
}

static Contacts touching(ScreenOut in, constant Frame& frame, float4 texel, depth2d<float, access::read> depth,
                         texture2d<float, access::read> occlusion) {
    return {frame, float2(in.position.x, texel.w - in.position.y), depth, occlusion};
}

fragment float4 contacts_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant float4& texel [[buffer(8)]],
                                  depth2d<float, access::read> depth [[texture(16)]],
                                  texture2d<float, access::read> occlusion [[texture(15)]]) {
    return touching(in, frame, texel, depth, occlusion).findContacts();
}

fragment float4 smooth_fragment(ScreenOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant float4& texel [[buffer(8)]],
                                depth2d<float, access::read> depth [[texture(16)]],
                                texture2d<float, access::read> occlusion [[texture(15)]]) {
    return touching(in, frame, texel, depth, occlusion).smoothContacts();
}

struct SplatOut {
    float4 position [[position]];
    float2 corner;
    float4 tone;
};

vertex SplatOut splat_vertex(uint vertexId [[vertex_id]], uint instanceId [[instance_id]], constant Frame& frame [[buffer(0)]],
                             const device uint* order [[buffer(2)]], constant float4& look [[buffer(8)]],
                             constant float4x4& place [[buffer(10)]], texture2d<uint, access::read> splats [[texture(9)]]) {
    Cloud cloud = {frame, splats};
    Cloud::Blob blob = cloud.splatBlob(int(order[instanceId]), int(vertexId), place, look.xy);
    if (blob.tone.a <= 0.0) return {float4(2.0, 2.0, 2.0, 1.0), blob.corner, blob.tone};
    return {reversed(frame, blob.place), blob.corner, blob.tone};
}

fragment float4 splat_fragment(SplatOut in [[stage_in]]) {
    Blot blot;
    return blot.splatPicture(in.corner, in.tone);
}

static float4 signedPart(short4 value) {
    return max(float4(value) / 32767.0, -1.0);
}

vertex SoilOut soil_vertex(uint vertexId [[vertex_id]], constant Frame& frame [[buffer(0)]], constant Lens& lens [[buffer(5)]],
                           constant Paint& patch [[buffer(9)]], const device SoilVertex* vertices [[buffer(11)]]) {
    SoilVertex source = vertices[vertexId];
    Place place = {frame};
    Place::Laid laid = place.layPatch(patch.rows[0], patch.rows[1], patch.rows[2].x, signedPart(source.place).xyz,
                                      signedPart(source.slide).xyz, signedPart(source.normals));
    float4 position = lens.matrix * float4(laid.world, 1.0);
    if (lens.cascade < 0) position = reversed(frame, position);
    return {position, laid.world, laid.normal, float4(source.look) / 65535.0};
}

vertex DepthOut soil_cast_vertex(uint vertexId [[vertex_id]], constant Frame& frame [[buffer(0)]], constant Lens& lens [[buffer(5)]],
                                 constant Paint& patch [[buffer(9)]], const device SoilVertex* vertices [[buffer(11)]]) {
    SoilVertex source = vertices[vertexId];
    Place place = {frame};
    Place::Laid laid = place.layPatch(patch.rows[0], patch.rows[1], patch.rows[2].x, signedPart(source.place).xyz,
                                      signedPart(source.slide).xyz, signedPart(source.normals));
    float4 position = lens.matrix * float4(laid.world, 1.0);
    position.z = (position.z + position.w) * 0.5;
    return {position, float2(0.0)};
}

fragment float4 soil_fragment(SoilOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Lamps& lamps [[buffer(7)]],
                              constant Globes& globes [[buffer(12)]], texture2d<float> sky [[texture(3)]],
                              depth2d_array<float> shadow [[texture(4)]], texture2d<uint, access::read> cells [[texture(5)]],
                              texture2d<float, access::read> shelter [[texture(10)]], depth2d_array<float> lampShadow [[texture(13)]],
                              depth2d_array<float> farShade [[texture(14)]], texture2d<float, access::read> occlusion [[texture(15)]]) {
    Soil soil = {frame, upward(frame, in.position), sky, shadow, lamps, cells, shelter, lampShadow, farShade, occlusion, globes};
    return soil.shadeGround(in.world, in.normal, in.look);
}
