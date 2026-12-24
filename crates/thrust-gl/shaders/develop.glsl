uniform sampler2D scene;
uniform sampler2D bloom;
uniform sampler2D shafts;
uniform vec4 params[4];
in vec2 uv;
out vec4 color;

vec3 filmic(vec3 value) {
    value = max(value - 0.002, 0.0);
    return (value * (6.2 * value + 0.5)) / (value * (6.2 * value + 1.7) + 0.06);
}

void main() {
    vec3 value = texture(scene, uv).rgb;
    vec2 away = uv - 0.5;
    float reach = dot(away, away);
    float split = params[2].y * reach;
    if (split > 0.0005) {
        value.r = mix(value.r, texture(scene, uv - away * split).r, 0.85);
        value.b = mix(value.b, texture(scene, uv + away * split).b, 0.85);
    }
    value += texture(bloom, uv).rgb * params[0].w;
    if (params[3].w > 0.0) {
        value += texture(shafts, uv).rgb * params[3].rgb * params[3].w;
    }
    value *= params[0].z * params[1].rgb * (1.0 - params[2].x * smoothstep(0.08, 0.6, reach));
    value = filmic(value);
    value = mix(value, value * value * (3.0 - 2.0 * value), params[1].w - 1.0) * params[2].z;
    color = vec4(value, dot(value, vec3(0.299, 0.587, 0.114)));
}
