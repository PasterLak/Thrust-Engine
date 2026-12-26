layout(location = 0) in vec4 birth;
layout(location = 1) in vec4 thrown;
layout(location = 2) in vec4 lit;
layout(location = 3) in vec4 sort;

uniform int cascade;

out vec2 corner;
out vec3 glowing;
out vec3 lighted;
out float opacity;
flat out int form;

void main() {
    Speck speck;
    speck.birth = birth;
    speck.thrown = thrown;
    speck.lit = lit;
    speck.sort = sort;
#if defined(TRAIL)
    Spot spot = trailSpot(speck, gl_VertexID);
#elif defined(DEPTH_ONLY)
    Spot spot = speckSpot(speck, gl_VertexID, true);
#else
    Spot spot = speckSpot(speck, gl_VertexID, false);
#endif
    corner = spot.corner;
    glowing = spot.glowing;
    lighted = spot.lighted;
    opacity = spot.opacity;
    form = spot.form;
#ifdef DEPTH_ONLY
    gl_Position = frame.cascades[cascade] * vec4(spot.world, 1.0);
#else
    gl_Position = frame.viewProjection * vec4(spot.world, 1.0);
#endif
    if (!spot.shown) gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
}
