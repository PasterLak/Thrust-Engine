uniform sampler2D source;
uniform vec4 params[1];
in vec2 uv;
out vec3 color;

void main() {
    vec2 offset = params[0].xy;
    vec3 sum = texture(source, uv + offset).rgb + texture(source, uv - offset).rgb;
    sum += texture(source, uv + vec2(offset.x, -offset.y)).rgb;
    sum += texture(source, uv + vec2(-offset.x, offset.y)).rgb;
    sum *= 0.25;
    float threshold = params[0].z;
    if (threshold > 0.0) {
        float peak = max(sum.r, max(sum.g, sum.b));
        float kept = max(peak - threshold, 0.0);
        sum *= kept / (max(peak, 1e-4) * (1.0 + 0.08 * kept));
    }
    color = sum;
}
