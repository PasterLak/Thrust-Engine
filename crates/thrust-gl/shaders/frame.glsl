#define PI 3.14159265

const uint FOLIAGE = 1u;
const uint WINDOW = 4u;
const uint LAMP = 8u;
const uint GRASS = 16u;
const uint TINTED = 32u;
const uint TERRAIN = 256u;
const uint NEEDLES = 2048u;
const uint BLENDED = 16384u;
const uint GLOW = 16777216u;
const uint LEAFY = FOLIAGE | GRASS | NEEDLES;

layout(std140) uniform Frame {
    mat4 viewProjection;
    mat4 cascades[4];
    vec4 ambient[4];
    vec4 splits;
    vec4 cascadeTexels;
    vec3 eye;
    float time;
    vec3 right;
    float tanX;
    vec3 up;
    float tanY;
    vec3 forward;
    float exposure;
    vec3 light;
    float night;
    vec3 lightColor;
    float cloudCover;
    vec3 sun;
    float snow;
    vec3 moon;
    float wetness;
    vec2 windHeading;
    float wind;
    float mist;
    vec2 size;
    float cellScale;
    float cellBias;
    float rain;
    float snowfall;
    float shadowTexel;
    float moonlit;
};

float luminance(vec3 color) {
    return dot(color, vec3(0.2126, 0.7152, 0.0722));
}

float hash21(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

float valueNoise(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    float low = mix(hash21(cell), hash21(cell + vec2(1.0, 0.0)), f.x);
    float high = mix(hash21(cell + vec2(0.0, 1.0)), hash21(cell + vec2(1.0)), f.x);
    return mix(low, high, f.y);
}

float fbm(vec2 p) {
    return valueNoise(p) * 0.57 + valueNoise(p * 2.03 + 17.0) * 0.29 + valueNoise(p * 4.01 + 5.0) * 0.14;
}
