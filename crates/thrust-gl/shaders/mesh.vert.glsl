layout(location = 0) in vec3 position;
layout(location = 1) in vec2 normal;
layout(location = 2) in vec2 uv;
layout(location = 3) in uint instance;
layout(location = 4) in uvec4 joints;
layout(location = 5) in vec4 weights;

uniform ivec4 morphs;
uniform int cascade;
uniform mat4 lens;

out vec2 surfaceUv;
out vec3 worldPosition;
out vec3 worldNormal;
flat out vec2 origin;
flat out float still;

invariant gl_Position;

void main() {
    Shape shape;
    shape.place = position;
    shape.facing = decodeNormal(normal);
    Joints bent;
    bent.bones = ivec4(joints);
    bent.weights = weights;
    bent.morphs = morphs;
    bent.number = gl_VertexID;
    Placed placed = placeVertex(instance, shape, bent);
    surfaceUv = uv;
    worldPosition = VEIL ? placed.eye : placed.world;
    worldNormal = VEIL ? placed.local : placed.normal;
    origin = placed.origin;
    still = instance >> 31u == 0u ? 1.0 : 0.0;
    if (SHADOW) {
        vec4 world = vec4(placed.world, 1.0);
        gl_Position = cascade < 0 ? lens * world : frame.cascades[cascade] * world;
    } else {
        gl_Position = frame.viewProjection * vec4(placed.world, 1.0);
    }
}
