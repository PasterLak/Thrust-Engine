import glsl;

#define GLOBES
#define BLOCK(name) struct name
#define NAMED(name)
#define PACKED float3
#define HELD static
#define VARIANT(kind, name, value) [SpecializationConstant] const kind name = value

VARIANT(bool, SKINNED, false);
VARIANT(bool, CUTOUT, false);
VARIANT(bool, NORMAL_MAP, false);
VARIANT(int, CASCADES, 1);
VARIANT(int, SHADOW_TAPS, 1);
VARIANT(int, LAMP_LAYERS, 1);
VARIANT(bool, LAYERED, false);
VARIANT(bool, STUDIO, false);
VARIANT(bool, VEIL, false);
VARIANT(bool, SHELTER, false);
VARIANT(bool, REFLECTIONS, false);
VARIANT(bool, MIRRORS, false);
VARIANT(bool, LAMP_SHADOWS, false);
VARIANT(bool, PAINTED, false);
VARIANT(int, SHAFT_STEPS, 1);
VARIANT(int, BLUR_STEPS, 1);

static vec2 pixel;
static bool frontFacing;

#include "blocks.glsl"

struct Call {
    mat4 lens;
    vec4 rows[4];
    ivec4 morphs;
    int cascade;
    int spare;
    ivec2 rest;
};

struct ScreenOut {
    float4 position : SV_Position;
    float2 corner;
};

[[vk::binding(0, 0)]] ConstantBuffer<Frame> frame;
[[vk::binding(0, 3)]] ConstantBuffer<Call> call;

static const float NEAREST = 0.1;
static const float FARTHEST = 6000.0;

vec2 upward(vec4 position) {
    return vec2(position.x, frame.size.y - position.y);
}

vec4 reversed(vec4 position) {
    float exact = NEAREST * (FARTHEST - position.w) / (FARTHEST - NEAREST);
    position.z = frame.passing.x > 0.0 ? (position.w - position.z) * 0.5 : exact;
    return position;
}

vec4 seen(vec3 world) {
    return reversed(frame.viewProjection * vec4(world, 1.0));
}

vec4 shadowed(vec3 world) {
    vec4 spot = vec4(world, 1.0);
    vec4 position = call.cascade >= 0 ? frame.cascades[call.cascade] * spot : call.lens * spot;
    position.z = (position.z + position.w) * 0.5;
    return position;
}
