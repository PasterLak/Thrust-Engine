constant Frame& frame;
vec2 pixel;
texture2d<float> skyMap;

vec3 skyTexel(vec2 uv, float lod) {
    return skyMap.sample(smoothly, uv, level(lod)).rgb;
}
