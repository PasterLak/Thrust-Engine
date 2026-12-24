in vec2 place;
flat in float reach;
flat in vec4 color_in;
flat in vec4 shape_in;
out vec4 color;

void main() {
    vec2 away = vec2(max(abs(place.x) - reach, 0.0), place.y);
    float span = shape_in.z > 0.5 ? max(away.x + shape_in.x, abs(away.y)) : length(away);
    float core = clamp(shape_in.x - span + 0.6, 0.0, 1.0);
    float halo = shape_in.y > 0.0 ? clamp(1.0 - (span - shape_in.x) / shape_in.y, 0.0, 1.0) : 0.0;
    float cover = core * color_in.a;
    color = vec4(color_in.rgb * (cover + halo * halo * 0.22 * color_in.a), cover);
}
