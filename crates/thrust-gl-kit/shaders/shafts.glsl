uniform sampler2D source;
uniform vec4 params[1];
in vec2 uv;
out vec3 color;

const int STEPS = 16;

void main() {
    vec2 way = (params[0].xy - uv) * (0.9 / float(STEPS));
    float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec2 place = uv + way * (0.35 + 0.3 * jitter);
    float weight = 1.0;
    vec3 sum = vec3(0.0);
    for (int index = 0; index < STEPS; index++) {
        sum += min(texture(source, place).rgb, vec3(4.0)) * weight;
        weight *= 0.9;
        place += way;
    }
    vec2 away = (uv - params[0].xy) * vec2(params[0].z, 1.0);
    color = sum * (exp(-1.6 * dot(away, away)) / float(STEPS));
}
