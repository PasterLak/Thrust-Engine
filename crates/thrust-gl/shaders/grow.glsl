uniform sampler2D source;
uniform vec4 params[1];
in vec2 uv;
out vec3 color;

void main() {
    vec2 offset = params[0].xy * 0.75;
    vec3 sum = texture(source, uv + offset).rgb + texture(source, uv - offset).rgb;
    sum += texture(source, uv + vec2(offset.x, -offset.y)).rgb;
    sum += texture(source, uv + vec2(-offset.x, offset.y)).rgb;
    color = sum * 0.25 * params[0].z;
}
