layout(location = 0) in vec4 position;
layout(location = 1) in vec4 slide;
layout(location = 2) in vec4 normals;
layout(location = 3) in vec4 look;

uniform vec4 paint[4];
uniform mat4 lens;

out vec3 worldPosition;
out vec3 worldNormal;
out vec4 soil;

vec3 turned(vec4 turn, vec3 value) {
    vec3 across = cross(turn.xyz, value);
    return value + 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

void main() {
    float away = length(paint[1].xyz + turned(paint[0], position.xyz * paint[2].x) - frame.eye) / paint[1].w;
    float share = saturate(away * 10.0 - 9.0);
    worldPosition = paint[1].xyz + turned(paint[0], (position.xyz + slide.xyz * share) * paint[2].x);
    worldNormal = turned(paint[0], mix(decodeNormal(normals.xy), decodeNormal(normals.zw), share));
    soil = look;
    gl_Position = lens * vec4(worldPosition, 1.0);
}
