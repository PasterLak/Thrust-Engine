layout(location = 0) in vec4 position;
layout(location = 1) in vec4 slide;
layout(location = 2) in vec4 normals;
layout(location = 3) in vec4 look;

uniform vec4 paint[4];
uniform mat4 lens;

out vec3 worldPosition;
out vec3 worldNormal;
out vec4 soil;

void main() {
    Laid laid = layPatch(paint[0], paint[1], paint[2].x, position.xyz, slide.xyz, normals);
    worldPosition = laid.world;
    worldNormal = laid.normal;
    soil = look;
    gl_Position = lens * vec4(worldPosition, 1.0);
}
