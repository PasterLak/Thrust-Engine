uniform sampler2D picture;
uniform vec4 params[1];
in vec2 uv;
out vec4 color;

vec3 smooth_edges() {
    vec2 offset = params[0].xy * 0.5;
    vec4 middle = texture(picture, uv);
    float north_west = texture(picture, uv + vec2(-offset.x, offset.y)).a;
    float north_east = texture(picture, uv + offset).a;
    float south_west = texture(picture, uv - offset).a;
    float south_east = texture(picture, uv + vec2(offset.x, -offset.y)).a;
    float low = min(middle.a, min(min(north_west, north_east), min(south_west, south_east)));
    float high = max(middle.a, max(max(north_west, north_east), max(south_west, south_east)));
    if (high - low < max(0.04, high * 0.12)) {
        return middle.rgb;
    }
    vec2 way = vec2(south_west + south_east - north_west - north_east, north_west + south_west - north_east - south_east);
    float reduce = (north_west + north_east + south_west + south_east) * 0.03 + 0.008;
    way = clamp(way / (min(abs(way.x), abs(way.y)) + reduce), -6.0, 6.0) * params[0].xy;
    vec4 near = 0.5 * (texture(picture, uv - way * 0.1667) + texture(picture, uv + way * 0.1667));
    vec4 wide = near * 0.5 + 0.25 * (texture(picture, uv - way * 0.5) + texture(picture, uv + way * 0.5));
    return wide.a < low || wide.a > high ? near.rgb : wide.rgb;
}

void main() {
    float grain = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)) + params[0].z));
    color = vec4(smooth_edges() + (grain - 0.5) / 160.0, 1.0);
}
