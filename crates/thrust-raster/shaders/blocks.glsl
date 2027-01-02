#define FOLIAGE 1u
#define WINDOW 4u
#define LAMP 8u
#define GRASS 16u
#define TINTED 32u
#define TERRAIN 256u
#define NEEDLES 2048u
#define BLENDED 16384u
#define LIGHT 1048576u
#define GLOW 16777216u
#define INK 33554432u
#define PIT 67108864u
#define PORTAL 134217728u
#define SHELL 268435456u
#define LEAFY (FOLIAGE | GRASS | NEEDLES)

BLOCK(Frame) {
    mat4 viewProjection;
    mat4 cascades[4];
    vec4 ambient[4];
    vec4 splits;
    vec4 cascadeTexels;
    PACKED eye;
    float time;
    PACKED right;
    float tanX;
    PACKED up;
    float tanY;
    PACKED forward;
    float exposure;
    PACKED light;
    float night;
    PACKED lightColor;
    float cloudCover;
    PACKED sun;
    float snow;
    PACKED moon;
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
    float edges;
    PACKED axis;
    float lampCount;
    vec4 shelterPlace;
    vec4 shelterSize;
    vec4 passing;
    vec4 mirror;
    vec4 probe[6];
    PACKED studioSky;
    float pitGlow;
    PACKED studioAmbient;
    float hazeDensity;
    PACKED pitCenter;
    float shadowGlow;
    PACKED hazeColor;
    float hazeHeight;
    PACKED beamBase;
    float beamRadius;
    PACKED beamColor;
    float beamHeight;
    vec4 anchor;
    vec4 space;
    mat4 farShade;
    vec4 farShadeInfo;
    vec4 gain;
    vec4 backdrop;
    vec4 looks;
    vec4 moved;
    mat4 before;
    vec4 bend;
} NAMED(frame);

BLOCK(Surface) {
    PACKED tint;
    float emissive;
    float roughnessScale;
    float metalScale;
    float uvScale;
    float cutoff;
    uint flags;
    float coat;
    float sheen;
    float brushed;
    vec4 values[2];
    vec4 scatter;
} NAMED(surface);

BLOCK(Lamps) {
    vec4 places[64];
    vec4 colors[64];
    vec4 cones[64];
    vec4 shades[64];
} NAMED(lamps);
