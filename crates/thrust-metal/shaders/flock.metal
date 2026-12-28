struct FlockOut {
    float4 position [[position]];
    float2 corner;
    float3 glowing;
    float3 lighted;
    float opacity;
    int form [[flat]];
};

struct FlockIn {
    constant Frame& frame [[buffer(0)]];
    const device float4* specks [[buffer(1)]];
    constant Kinds& swarm [[buffer(2)]];
};

static Flock::Speck thrownSpeck(const device float4* specks, uint number) {
    Flock::Speck speck;
    speck.birth = specks[number * 4];
    speck.thrown = specks[number * 4 + 1];
    speck.lit = specks[number * 4 + 2];
    speck.sort = specks[number * 4 + 3];
    return speck;
}

static FlockOut shownSpot(Flock::Spot spot, float4 position) {
    FlockOut out;
    out.position = spot.shown ? position : float4(2.0, 2.0, 2.0, 1.0);
    out.corner = spot.corner;
    out.glowing = spot.glowing;
    out.lighted = spot.lighted;
    out.opacity = spot.opacity;
    out.form = spot.form;
    return out;
}

vertex FlockOut speck_vertex(FlockIn in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    Flock flock = {in.frame, in.swarm};
    Flock::Spot spot = flock.speckSpot(thrownSpeck(in.specks, instanceId), int(vertexId), false);
    return shownSpot(spot, seen(in.frame, spot.world));
}

vertex FlockOut trail_vertex(FlockIn in, uint vertexId [[vertex_id]], uint instanceId [[instance_id]]) {
    Flock flock = {in.frame, in.swarm};
    Flock::Spot spot = flock.trailSpot(thrownSpeck(in.specks, instanceId), int(vertexId));
    return shownSpot(spot, seen(in.frame, spot.world));
}

vertex FlockOut speck_shadow_vertex(FlockIn in, constant Lens& lens [[buffer(5)]], uint vertexId [[vertex_id]],
                                    uint instanceId [[instance_id]]) {
    Flock flock = {in.frame, in.swarm};
    Flock::Spot spot = flock.speckSpot(thrownSpeck(in.specks, instanceId), int(vertexId), true);
    return shownSpot(spot, shadowed(in.frame, lens, spot.world));
}

fragment float4 speck_fragment(FlockOut in [[stage_in]], constant Frame& frame [[buffer(0)]], texture2d<float> sky [[texture(3)]],
                               depth2d_array<float> shadow [[texture(4)]]) {
    Embers embers = {frame, in.position.xy, sky, shadow};
    return embers.shadeSpeck(in.corner, in.glowing, in.lighted, in.opacity, in.form);
}

fragment void speck_shadow_fragment(FlockOut in [[stage_in]], constant Frame& frame [[buffer(0)]],
                                    texture2d<float> sky [[texture(3)]], depth2d_array<float> shadow [[texture(4)]]) {
    Embers embers = {frame, in.position.xy, sky, shadow};
    embers.castSpeck(in.corner, in.opacity, in.form);
}
