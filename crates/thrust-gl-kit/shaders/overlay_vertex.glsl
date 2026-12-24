layout(location = 0) in vec2 corner;
layout(location = 1) in vec4 ends;
layout(location = 2) in vec4 tint;
layout(location = 3) in vec4 shape;
uniform vec4 params[1];
out vec2 place;
flat out float reach;
flat out vec4 color_in;
flat out vec4 shape_in;

void main() {
    vec2 way = ends.zw - ends.xy;
    float size = length(way);
    vec2 along = size > 1e-4 ? way / size : vec2(1.0, 0.0);
    float border = shape.x + shape.y + 1.5;
    reach = size * 0.5;
    place = corner * vec2(reach + border, border);
    vec2 point = (ends.xy + ends.zw) * 0.5 + along * place.x + vec2(-along.y, along.x) * place.y;
    color_in = tint;
    shape_in = shape;
    gl_Position = vec4(point.x / params[0].x * 2.0 - 1.0, 1.0 - point.y / params[0].y * 2.0, 0.0, 1.0);
}
