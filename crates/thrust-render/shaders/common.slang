#ifndef THRUST_COMMON
#define THRUST_COMMON

static const float PI = 3.14159265;
static const uint USE_VOLUME = 1;
static const uint USE_REFLECTIONS = 2;
static const uint USE_BOUNCE = 4;
static const uint USE_RELIEF = 8;
static const uint USE_FLARE = 16;
static const uint USE_OCCLUSION = 32;
static const uint USE_EDGES = 64;
static const uint USE_MORE_RAYS = 128;
static const uint USE_RECONSTRUCTION = 256;
static const uint USE_RESAMPLING = 512;
static const uint USE_KEPT_BOUNCE = 1024;
static const uint USE_GLASS = 2048;
static const uint USE_LEAN = 4096;
static const uint USE_DIRECT = 8192;
static const uint USE_SHADOW_RAYS = 16384;
static const uint SUN_LEVELS = 8;
static const uint SUN_SIDE = 64;
static const uint USE_HELD = 32768;
static const float FAR = 1.0e8;

struct Vertex {
    float3 position;
    uint normal;
    float2 uv;
};

struct GeometryRecord {
    Vertex* vertices;
    uint* indices;
    uint material;
    uint earlier;
    Vertex* rest;
};

struct Material {
    uint albedo;
    uint normal;
    uint arm;
    uint height;
    float3 color;
    float emissive;
    float roughness;
    float metal;
    float uvScale;
    uint flags;
    float verge;
    uint base;
    float ior;
    float scatter;
    float coat;
    float sheen;
    float brushed;
    uint finish;
};

struct Light {
    float3 position;
    float radius;
    float3 color;
    uint flags;
    float clearance;
    float bulb;
    uint axis;
    uint up;
    float2 shape;
    uint cookie;
    uint profile;
};

struct Particle {
    float3 position;
    float life;
    float3 velocity;
    float age;
    uint look;
    uint light;
    uint resting;
    uint spare;
};

struct ParticleKind {
    float3 color;
    float size;
    float3 lastColor;
    float lastSize;
    float glow;
    float opacity;
    float gravity;
    float drag;
    float wind;
    float impact;
    float stretch;
    float spin;
    float fade;
    uint shape;
    float trail;
    uint model;
    uint2 blas;
    float body;
    uint padding;
};

struct Burst {
    float3 position;
    float radius;
    float3 direction;
    float spread;
    float2 speed;
    float2 life;
    uint kind;
    uint first;
    uint count;
    uint capacity;
    uint firstTrail;
    uint firstModel;
    uint lamp;
    uint padding;
};

struct ParticleBox {
    float3 low;
    float3 high;
};

struct GlowSpot {
    float3 origin;
    float reach;
    float peak;
    float radius;
    uint padding[2];
};

struct GlowSum {
    uint red;
    uint green;
    uint blue;
    uint weight;
    int x;
    int y;
    int z;
    uint wide;
};

struct ParticleTrail {
    float3 points[8];
};

struct ParticleHead {
    ParticleBox* boxes;
    GlowSum* sums;
    ParticleTrail* trails;
    uint* trailOwners;
    uint* modelOwners;
    uint trailCount;
    uint modelCount;
    uint lampCount;
    uint firstLamp;
    float unit;
    uint padding;
    uint2 shape;
    GlowSpot spots[64];
};

struct Decal {
    float4 rows[3];
    uint material;
    float opacity;
    uint axis;
    uint side;
};

struct Board {
    float3 corner;
    uint width;
    float3 right;
    uint height;
    float3 down;
    float opacity;
    uint* pixels;
    uint spare[2];
};

struct LightCell {
    uint key;
    uint stamp;
    uint2 light;
}

struct LampNode {
    float3 low;
    uint next;
    float3 high;
    uint lamp;
};

struct LampPull {
    float3 center;
    uint packed;
};

struct Emitter {
    float* shares;
    uint geometry;
    uint instance;
    uint count;
    float area;
    uint padding[2];
};

struct RoomRecord {
    float3 origin;
    float sill;
    float3 lamp;
    float glow;
    float3 size;
    float spacing;
    float2 window;
    uint light;
    uint padding;
};

struct InstanceRecord {
    float4 rows[3];
    uint2 blas;
    uint packed;
    uint kind;
    float4 motion;
    uint tint;
    uint padding[3];
};

struct AnimatedInstance {
    float4 rows[3];
    uint packed;
    uint flags;
    uint2 blas;
};

struct GuideRecord {
    float4 now[3];
    float4 before[3];
    uint packed;
    uint tint;
    uint2 blas;
};

struct DeformRecord {
    Vertex* sources[2];
    Vertex* target;
    uint count;
    uint earlier;
};

struct Footprint {
    float2 place;
    float2 heading;
    float height;
    float time;
    float wet;
    float side;
};

static const uint SPLASHES = 8;

struct Splash {
    float2 place;
    float2 drift;
    float height;
    float time;
    float strength;
    float seed;
};

struct TrampleSlot {
    uint2 blas;
    uint instance;
    uint geometry;
    uint source;
    uint vertices;
    uint triangles;
    uint capacity;
};

static const uint TRAMPLE_SLOTS = 14;
static const uint PRESSERS = 9;

struct Presser {
    float2 place;
    float height;
    float radius;
};

struct Tracks {
    TrampleSlot slots[TRAMPLE_SLOTS];
    Footprint prints[64];
    Splash splashes[SPLASHES];
    float2 center;
    float radius;
    uint count;
    float2 walker;
    float reach;
    float standing;
    Presser pressers[PRESSERS];
    Presser earlier[PRESSERS];
    float stir;
    uint unused;
};

struct Reservoir {
    uint direction;
    uint reach;
    uint radiance;
    uint state;
    uint lamp;
    float lampWeight;
};

struct Cluster {
    float3 center;
    float radius;
    uint geometry;
    uint firstTriangle;
    uint firstWord;
    uint counts;
};

struct MeshRecord {
    float3 center;
    float radius;
    uint firstCluster;
    uint clusterCount;
    uint triangles;
    uint traits;
    uint coarseCluster;
    uint coarseCount;
    uint farCluster;
    uint farCount;
};

struct ClusterRef {
    uint instance;
    uint cluster;
};

struct RasterHead {
    uint firstGroups[3];
    uint secondGroups[3];
    uint draws[12];
    uint candidateCount;
    uint waitingCount;
    uint drawn[2];
    uint drawnBefore[2];
    uint limit;
    uint fineCount;
    Cluster* clusters;
    MeshRecord* meshes;
    uint* words;
    ClusterRef* candidates;
    ClusterRef* waiting;
    ClusterRef* visible;
    float* pyramid;
    uint* closeness;
};

struct RoofHead {
    uint groups[4];
    uint draws[6];
    uint drawn[2];
    float4 rows[3];
    float texel;
    float scale;
    uint map;
    uint candidateCount;
    ClusterRef* items;
    ClusterRef* candidates;
    uint limit;
    uint candidateLimit;
};

struct SunPage {
    uint owner;
    uint used;
    uint stale;
};

struct SunPose {
    float3 center;
    uint packed;
    uint axes[5];
};

struct SunHead {
    uint groups[4];
    uint draws[9];
    uint drawn[2];
    uint dirty;
    float4 axes[3];
    float2 offsets[SUN_LEVELS];
    int2 first[SUN_LEVELS];
    float pixel;
    uint atlas;
    uint turn;
    uint due;
    uint reset;
    uint levels;
    uint wanted;
    uint asked;
    uint spare;
    uint resting;
    uint candidateCount;
    uint candidateLimit;
    uint limit;
    uint padding;
    uint* entries;
    uint* seen;
    SunPage* pages;
    uint* asks;
    uint* spares;
    uint* rested;
    uint* drawing;
    float* coarser;
    uint* waiting;
    ClusterRef* candidates;
    ClusterRef* items;
    SunPose* poses;
    uint2 rows[SUN_LEVELS * SUN_SIDE];
};

struct VolumeRecord {
    float3 position;
    float reach;
    float3 axis;
    float radius;
    float3 low;
    float spread;
    float3 high;
    float drift;
    float3 color;
    float density;
    float3 glow;
    float speed;
    float seed;
    float detail;
    float lightStep;
    float flame;
    float puffs;
};

struct SmokeSource {
    float3 place;
    float radius;
    float3 velocity;
    float smoke;
    float heat;
    float fuel;
};

struct SmokeBox {
    float3 low;
    float cell;
    uint3 count;
    uint tiles;
    float3 color;
    uint atlas;
    uint2* stream;
    uint2* streamBefore;
    uint2* matter;
    uint2* matterBefore;
    float* pressure;
    float* gain;
    uint* walls;
    SmokeSource* sources;
    uint sourceCount;
    uint turn;
    uint fresh;
    float delta;
    float glow;
    float rise;
    float weight;
    float cooling;
    float fading;
    float burning;
    float soot;
    float wind;
    float turbulence;
    float curl;
};

struct Stirrer {
    float3 place;
    float radius;
    float3 earlier;
    float padding;
};

struct Influence {
    uint2 binds;
    uint2 weights;
};

struct MorphDelta {
    float3 position;
    uint normal;
};

struct SkinRecord {
    Vertex* rest;
    Influence* influences;
    MorphDelta* morphs;
    Vertex* target;
    float4* bones[2];
    uint count;
    uint earlier;
    uint boneCount;
    uint firstMorph;
    uint morphCount;
    uint padding[3];
};

struct GroundVertex {
    int16_t4 place;
    int16_t4 slide;
    uint2 normals;
    uint2 look;
};

struct SoilJob {
    float3 way;
    float fades;
    float radius;
    uint slot;
    uint padding[2];
};

struct SoilHead {
    GroundVertex* sources;
    Vertex* targets;
    uint globe;
    uint padding[3];
    SoilJob jobs[1];
};

struct Globes {
    float4 ways[16];
    float4 sizes[16];
    float4 grounds[16];
    float4 seconds[16];
    float4 glows[16];
    float4 airs[16];
    float4 turns[16];
    float4 suns[16];
    float4 rings[16];
};

struct Shroud {
    float2 origin;
    float2 inverse;
    uint2 cells;
    float dimBrightness;
    float dimSaturation;
    float dimGamma;
    float darkBrightness;
    float outsideValue;
    float outsideFade;
    uint* values;
};

struct Rut {
    float2 place;
    float2 heading;
    float2 half;
    float kind;
    float strength;
};

struct Ruts {
    float2 origin;
    float2 inverse;
    float2 texel;
    uint picture;
    float strength;
    float faintest;
    uint snowy;
    uint loose;
    uint padding;
    float2 fade;
    Rut* list;
};

struct Sprite {
    float3 position;
    float size;
    float3 color;
    float opacity;
    float4 axis;
    uint shape;
    float seed;
    float age;
    float heat;
};

struct Sprites {
    Sprite* list;
    uint noise;
    float glow;
    float haze;
    uint padding[3];
};

static const uint LAMP_TILES = 68;
static const uint LAMP_LIMIT_MAPS = 256;

struct LampView {
    float4 rows[4];
    float3 center;
    float reach;
    float clearance;
    uint padding[3];
};

struct LampMap {
    uint tiles[6];
    float near;
    uint narrow;
};

struct LampHead {
    uint groups[4];
    uint candidateCount;
    uint candidateLimit;
    uint limit;
    uint viewCount;
    ClusterRef* items;
    ClusterRef* candidates;
    uint drawn[LAMP_TILES * 2];
    uint draws[LAMP_TILES * 6];
    LampView views[LAMP_TILES];
    LampMap maps[LAMP_LIMIT_MAPS];
};

struct Interior {
    float haze;
    uint beam;
    float memory;
    float vignette;
    float grain;
    float bloomFloor;
    float bloomStrength;
    float saturation;
    float3 dust;
    float heatSize;
    float2 dustCenter;
    float2 groundFog;
    float3 heat;
    float chroma;
    float specks;
    uint firstLamp;
    uint lampAtlas;
    float relief;
    LampHead* shadows;
    float2 adaptation;
};

struct DressRecord {
    float4 values[2];
    uint shader;
    uint spare[3];
};

struct PageHead {
    uint first[8];
    uint2 grid;
    float2 texel;
    uint floors;
    uint levels;
};

struct PageBook {
    PageHead* heads;
    uint* floors;
    uint* asked;
    float bias;
    uint spare;
};

struct Paths {
    uint bounces;
    uint panes;
    uint detailedBounces;
    uint roomBounces;
    uint sureBounces;
    float brightest;
    float spread;
    uint fine;
    float denoise;
    uint firstSample;
    uint pathSpare[2];
};

struct Frame {
    float4 viewProjection[4];
    float4 previousViewProjection[4];
    float3 eye;
    float time;
    float3 right;
    float tanX;
    float3 up;
    float tanY;
    float3 forward;
    uint index;
    float3 previousEye;
    float delta;
    float2 jitter;
    uint2 size;
    uint2 previousSize;
    uint2 outputSize;
    float3 lightDirection;
    float lightAngle;
    float3 lightColor;
    float night;
    float3 sunDirection;
    float cloudCover;
    float3 moonDirection;
    uint lightCount;
    GeometryRecord* geometries;
    Material* materials;
    Light* lights;
    float* exposure;
    InstanceRecord* instances;
    AnimatedInstance* animated;
    float4* previousTransforms;
    DeformRecord* deforms;
    uint* overlay;
    uint* feedback;
    RoomRecord* rooms;
    uint* roomLight;
    float4* bake;
    PageBook* pages;
    uint depth;
    uint previousDepth;
    uint normals;
    uint previousNormals;
    uint albedo;
    uint material;
    uint motion;
    uint light;
    uint lightHistory;
    uint nextLightHistory;
    uint moments;
    uint previousMoments;
    uint filterA;
    uint filterB;
    uint hdr;
    uint resolved;
    uint previousResolved;
    uint sky;
    uint screen;
    uint reset;
    uint debug;
    uint resolvedMips;
    float rain;
    float wetness;
    uint instanceCount;
    uint shelter;
    uint fog;
    uint previousFog;
    uint fogSum;
    float wind;
    float previousTime;
    float mist;
    uint features;
    float brightness;
    uint2 overlaySize;
    uint2 neuralSize;
    uint neuralColor;
    uint neuralMotion;
    uint neuralOutput;
    uint pictureFilter;
    float filterStrength;
    uint cloudNoise;
    uint anisotropy;
    float sharpness;
    float2 windHeading;
    uint guideDiffuse;
    uint guideSpecular;
    uint guideNormals;
    uint guideDistance;
    Reservoir* reservoirs;
    Reservoir* previousReservoirs;
    uint sea[3];
    uint seaWork[2];
    uint picture;
    uint lensTiles;
    float shutter;
    float aperture;
    float paperWhite;
    uint samples;
    float focus;
    float4* accumulated;
    Tracks* tracks;
    GuideRecord* guides;
    RasterHead* raster;
    uint visibility;
    uint drawnDepth;
    VolumeRecord* volumes;
    uint volumeCount;
    float aurora;
    float snow;
    float snowfall;
    Shroud* shroud;
    Ruts* ruts;
    Sprites* sprites;
    RoofHead* roofs;
    SunHead* sun;
    float fill;
    uint skyTurn;
    uint skyRow;
    float skyTime;
    SkinRecord* skins;
    float* sharedExposure;
    float3 axis;
    uint view;
    float2 ahead;
    float fovea;
    uint snowMaterial;
    uint* hidden;
    LampNode* lampNodes;
    LampPull* lampPulls;
    float* lampProfiles;
    Emitter* shining;
    uint lampNodeCount;
    uint steadyLamps;
    Particle* particles;
    ParticleKind* particleKinds;
    Burst* particleBursts;
    uint particleCount;
    uint decalNodeCount;
    Decal* decals;
    LampNode* decalNodes;
    ParticleHead* particleHead;
    uint particleFlags;
    uint particleSpare;
    Board* boards;
    LightCell* keptLight;
    uint backdrop;
    float backdropLevel;
    float2 backdropTurn;
    float backdropStrength;
    uint bloom;
    Globes* globes;
    SoilHead* soil;
    DressRecord* dresses;
    uint2 overlayCorner;
    float4 watchers[3];
    uint pane;
    uint parallel;
    Frame* firstEye;
    uint ripples[2];
    float2 rippleCenter;
    float2 rippleBefore;
    Stirrer* stirrers;
    uint stirrerCount;
    uint plumeCount;
    float rainbow;
    float autumn;
    float3 home;
    float air;
    float3 anchor;
    uint globeCount;
    SmokeBox* smoke;
    uint smokeCount;
    uint smokeSpare;
    float2 bend;
    float2 previousBend;
    float3 studioSky;
    float studioGlow;
    float3 studioAmbient;
    float hazeDensity;
    float3 pitCenter;
    float studioExposure;
    float3 hazeColor;
    float hazeHeight;
    float3 beamBase;
    float beamRadius;
    float3 beamColor;
    float beamHeight;
    float shadowGlow;
    uint padding[3];
    Interior interior;
    Paths paths;
};

struct Push {
    Frame* frame;
    uint source;
    uint target;
    uint stepSize;
    uint filterShadow;
};

[[vk::binding(0)]] Texture2D<float4> textures[];
[[vk::binding(1)]] RWTexture2D<float4> images[];
[[vk::binding(2)]] SamplerState samplers[6];
[[vk::binding(2)]] SamplerComparisonState comparers[7];
[[vk::binding(3)]] RaytracingAccelerationStructure scene;
[[vk::push_constant]] ConstantBuffer<Push> push;

static const uint NO_TEXTURE = 0xffffffff;
static const float SHARED_COUNT = 64.0;
static const float COAT_KIND = 2.0 / 255.0;
static const float SHEEN_KIND = 5.0 / 255.0;
static const float BRUSHED_METAL_KIND = 8.0 / 255.0;
static const float BRUSHED_KIND = 18.0 / 255.0;
static const float WINDOW_KIND = 0.2;
static const float SNOW_KIND = 0.15;
static const float GLASS_KIND = 0.05;
static const float SKIN_KIND = 0.235;
static const float GILDED_KIND = 0.1;
static const uint FLAG_FOLIAGE = 1;
static const uint FLAG_WET = 2;
static const uint FLAG_WINDOW = 4;
static const uint FLAG_LAMP = 8;
static const uint FLAG_GRASS = 16;
static const uint FLAG_TINTED = 32;
static const uint FLAG_RELIEF = 64;
static const uint FLAG_WEATHERED = 128;
static const uint FLAG_TERRAIN = 256;
static const uint FLAG_SEA = 512;
static const uint FLAG_DRIP = 1024;
static const uint FLAG_NEEDLES = 2048;
static const uint FLAG_PAINT = 4096;
static const uint FLAG_MOSS = 8192;
static const uint FLAG_BLENDED = 16384;
static const uint FLAG_CLOTH = 32768;
static const uint FLAG_TARMAC = 65536;
static const uint FLAG_WAX = 131072;
static const uint FLAG_BIRCH = 262144;
static const uint FLAG_SKIN = 1u << 19;
static const uint FLAG_LIGHT = 1u << 20;
static const uint FLAG_PACKED = 1u << 23;
static const uint FLAG_LAYERED = 1u << 21;
static const uint FLAG_SCREEN = 1u << 22;
static const uint FLAG_GLASS = 1u << 30;
static const uint FLAG_TURNS = 1u << 31;
static const uint FLAG_GLOW = 1u << 24;
static const uint FLAG_INK = 1u << 25;
static const uint FLAG_PIT = 1u << 26;
static const uint FLAG_PORTAL = 1u << 27;
static const uint FLAG_SHELL = 1u << 28;
static const uint FLAG_VEIL = 1u << 29;
static const uint FINISH_PAGED = 1u << 29;
[vk::constant_id(0)] const bool STUDIO = false;
[vk::constant_id(1)] const bool PARK_HIDDEN = false;
[vk::constant_id(5)] const bool INTERIOR = false;
#ifdef FINE_PATHS
static bool closeUp = false;
#else
static const bool closeUp = false;
#endif
[vk::constant_id(3)] const uint FEATURES = 0xffffffff;
[vk::constant_id(4)] const uint FINISHES = 0xffffffff;
static const uint FINISH_PAINTED = 1;
static const uint FINISH_LAYERED = 2;
static const uint FINISH_RUSTED = 4;
static const uint FINISH_SHEER = 8;
static const uint FINISH_GILDED = 16;
static const uint FINISH_LIT = 32;
static const uint FINISH_LACQUER = 1u << 8;
static const uint FINISH_TILES = 1u << 9;
static const uint FINISH_PUDDLES = 1u << 10;
static const uint FINISH_VARNISH = 1u << 11;
static const uint FINISH_FABRIC = 1u << 12;
static const uint FINISH_THIN = 1u << 13;
static const uint FINISH_FILM = 1u << 14;
static const uint FINISH_FLAME = 1u << 15;
static const uint FINISH_PANE = 1u << 16;
static const uint FINISH_AGED = 1u << 17;
static const uint FINISH_WEB = 1u << 18;
static const uint FINISH_SOIL = 1u << 30;
static const uint FINISH_TEXTURED = 1u << 31;
static const float MATTE_KIND = 0.1;

bool finished(uint finish, uint wanted) {
    return (FINISHES & wanted) != 0 && (finish & wanted) != 0;
}

bool has(uint flags, uint wanted) {
    return (FEATURES & wanted) != 0 && (flags & wanted) != 0;
}

static const uint FLAG_LEAFY = FLAG_FOLIAGE | FLAG_GRASS | FLAG_NEEDLES;
static const float SHELTER_EXTENT = 256.0;
static const uint2 FOG_TILE = uint2(128, 72);
static const uint2 FOG_GRID = uint2(8, 6);
static const uint FOG_SLICES = 48;
static const float FOG_NEAR = 0.6;
static const float FOG_FAR = 170.0;

struct Random {
    uint state;

    __init(uint2 pixel, uint frame, uint salt) {
        state = pixel.x + pixel.y * 8192u + frame * 67108859u + salt * 2654435761u;
        next();
    }

    [mutating] float next() {
        state = state * 747796405u + 2891336453u;
        uint word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
        return float(((word >> 22u) ^ word) >> 8u) / 16777216.0;
    }

    [mutating] float2 next2() {
        float a = next();
        return float2(a, next());
    }
}

float3 decodeOct(float2 packed) {
    float3 n = float3(packed, 1.0 - abs(packed.x) - abs(packed.y));
    float fold = max(-n.z, 0.0);
    n.x += n.x >= 0.0 ? -fold : fold;
    n.y += n.y >= 0.0 ? -fold : fold;
    return normalize(n);
}

float2 encodeOct(float3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    if (n.z >= 0.0) return n.xy;
    return (1.0 - abs(n.yx)) * float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
}

uint encodeVertexNormal(float3 normal) {
    normal /= max(abs(normal.x) + abs(normal.y) + abs(normal.z), 1e-20);
    float2 side = select(normal.xy >= 0.0, float2(1.0), float2(-1.0));
    float2 flat = normal.z < 0.0 ? (1.0 - abs(normal.yx)) * side : normal.xy;
    int2 packed = int2(round(clamp(flat, -1.0, 1.0) * 32767.0));
    return (uint(packed.x) & 0xffff) | (uint(packed.y) << 16);
}

float3 decodeVertexNormal(uint packed) {
    int2 bits = int2(int(packed << 16) >> 16, int(packed) >> 16);
    return decodeOct(max(float2(bits) / 32767.0, -1.0));
}

float4 transform(float4 columns[4], float3 p) {
    return columns[0] * p.x + columns[1] * p.y + columns[2] * p.z + columns[3];
}

float luminance(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

void basis(float3 n, out float3 t, out float3 b) {
    float s = n.z >= 0.0 ? 1.0 : -1.0;
    float a = -1.0 / (s + n.z);
    float c = n.x * n.y * a;
    t = float3(1.0 + s * n.x * n.x * a, s * c, -s * n.x);
    b = float3(c, s + n.y * n.y * a, -n.y);
}

float3 cosineDirection(float3 n, float2 u) {
    float3 t, b;
    basis(n, t, b);
    float r = sqrt(u.x);
    float phi = 2.0 * PI * u.y;
    return normalize(t * (r * cos(phi)) + b * (r * sin(phi)) + n * sqrt(max(1.0 - u.x, 0.0)));
}

float3 coneDirection(float3 axis, float angle, float2 u) {
    float3 t, b;
    basis(axis, t, b);
    float r = sqrt(u.x) * angle;
    float phi = 2.0 * PI * u.y;
    return normalize(axis + t * (r * cos(phi)) + b * (r * sin(phi)));
}

float3 anchored(float3 world) {
    Frame* frame = push.frame;
    return float3(world.x + frame->anchor.x, world.y - frame->home.y, world.z + frame->anchor.z);
}

float2 rooted(float2 root) {
    return floor((root + push.frame->anchor.xz) * 16.0 + 0.5) / 16.0;
}

float hash21(float2 p) {
    float3 q = fract(float3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

float fract(float x) { return x - floor(x); }
float3 fract(float3 x) { return x - floor(x); }

float4 fract(float4 x) { return x - floor(x); }

float valueNoise(float2 p) {
    float2 cell = floor(p);
    float2 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    float4 edges = fract(float4(cell, cell + 1.0) * 0.1031);
    float4 x = edges.xzxz;
    float4 y = edges.yyww;
    float4 mixed = x * (y + 33.33) + y * (x + 33.33) + x * (x + 33.33);
    x += mixed;
    y += mixed;
    float4 corners = fract((x + y) * x);
    float2 sides = lerp(corners.xz, corners.yw, f.x);
    return lerp(sides.x, sides.y, f.y);
}

float fbm(float2 p, int octaves) {
    float sum = 0.0;
    float weight = 0.5;
    [loop]
    for (int i = 0; i < octaves; i++) {
        sum += valueNoise(p) * weight;
        p = float2(p.x * 1.6 + p.y * 1.2, p.y * 1.6 - p.x * 1.2) + 17.3;
        weight *= 0.5;
    }
    return sum / (1.0 - pow(0.5, octaves));
}

float hash31(float3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}

float4 hashLayer(float4 x, float4 y, float z) {
    float4 mixed = x * (z + 31.32) + y * (y + 31.32) + z * (x + 31.32);
    return fract((x + mixed + y + mixed) * (z + mixed));
}

float valueNoise3(float3 p) {
    float3 cell = floor(p);
    float3 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    float3 near = fract(cell * 0.1031);
    float3 far = fract((cell + 1.0) * 0.1031);
    float4 x = float4(near.x, far.x, near.x, far.x);
    float4 y = float4(near.yy, far.yy);
    float4 corners = lerp(hashLayer(x, y, near.z), hashLayer(x, y, far.z), f.z);
    float2 sides = lerp(corners.xz, corners.yw, f.x);
    return lerp(sides.x, sides.y, f.y);
}

static const uint NOISE_SIDE = 64;
static const uint NOISE_TILE = NOISE_SIDE + 2;
static const uint NOISE_ROW = 8;

float4 volumeNoise(Frame* frame, float3 p) {
    float3 q = (p - floor(p)) * float(NOISE_SIDE);
    float z = q.z + float(NOISE_SIDE) - 0.5;
    uint near = uint(z) % NOISE_SIDE;
    uint far = (near + 1) % NOISE_SIDE;
    float extent = float(NOISE_TILE * NOISE_ROW);
    float2 a = (float2(uint2(near % NOISE_ROW, near / NOISE_ROW) * NOISE_TILE) + 1.0 + q.xy) / extent;
    float2 b = (float2(uint2(far % NOISE_ROW, far / NOISE_ROW) * NOISE_TILE) + 1.0 + q.xy) / extent;
    Texture2D<float4> noise = textures[frame->cloudNoise];
    return lerp(noise.SampleLevel(samplers[1], a, 0.0), noise.SampleLevel(samplers[1], b, 0.0), z - floor(z));
}

float fogDistance(float slice) {
    return FOG_NEAR * pow(FOG_FAR / FOG_NEAR, slice / float(FOG_SLICES));
}

float fogSlice(float distance) {
    return clamp(log(max(distance, FOG_NEAR) / FOG_NEAR) / log(FOG_FAR / FOG_NEAR), 0.0, 1.0) * float(FOG_SLICES);
}

float4 sampleFog(uint slot, float2 uv, float slice) {
    float level = clamp(slice, 0.0, float(FOG_SLICES) - 1.001);
    float2 texel = clamp(uv * float2(FOG_TILE), 0.5, float2(FOG_TILE) - 0.5);
    float2 extent = float2(FOG_TILE * FOG_GRID);
    uint near = uint(level);
    uint far = near + 1;
    float2 a = (texel + float2(uint2(near % FOG_GRID.x, near / FOG_GRID.x) * FOG_TILE)) / extent;
    float2 b = (texel + float2(uint2(far % FOG_GRID.x, far / FOG_GRID.x) * FOG_TILE)) / extent;
    return lerp(textures[slot].SampleLevel(samplers[1], a, 0.0), textures[slot].SampleLevel(samplers[1], b, 0.0), level - float(near));
}

bool mirrorsScene(Frame* frame) {
#ifdef THRUST_NO_RAYS
    return false;
#else
    return (frame->features & (USE_DIRECT | USE_REFLECTIONS)) != USE_DIRECT;
#endif
}

float openToSky(Frame* frame, float3 position) {
    float2 uv = (position.xz - frame->home.xz) / SHELTER_EXTENT + 0.5;
    if (any(uv <= 0.0) || any(uv >= 1.0)) return 1.0;
    float roof = textures[frame->shelter].SampleLevel(samplers[1], uv, 0.0).r;
    return 1.0 - smoothstep(0.35, 0.7, roof - (position.y - frame->home.y));
}

float gust(Frame* frame, float2 p, float time) {
    float2 heading = frame->windHeading;
    float travel = dot(p, heading);
    float aside = heading.x * p.y - heading.y * p.x;
    float wide = sin(travel * 0.06 - time * 0.9) + sin(travel * 0.023 + aside * 0.027 - time * 0.37);
    float quick = sin(travel * 0.45 - time * 2.7 + sin(aside * 0.21)) * 0.35;
    return frame->wind * (0.55 + 0.3 * wide + quick);
}

float bentAhead(Frame* frame, float across) {
    float share = frame->bend.x;
    if (share <= 0.0) return 1.0;
    float rest = 1.0 - share;
    float strength = share / rest;
    float k = across * across * rest * rest;
    float cosine = (sqrt(max(1.0 + k * (1.0 - strength * strength), 0.0)) - k * strength) / (k + 1.0);
    return cosine / (share + rest * cosine);
}

float4 bent(float2 bend, float4 clip) {
    if (bend.x <= 0.0 || clip.w <= 0.0) return clip;
    clip.w = lerp(clip.w, length(float2(clip.x * bend.y, clip.w)), bend.x);
    return clip;
}

float4 projectClip(Frame* frame, float3 position) {
    return bent(frame->bend, transform(frame->viewProjection, position));
}

float3 sideways(Frame* frame, float3 position) {
    if (frame->bend.x <= 0.0) return frame->right;
    float3 away = position - frame->eye;
    float2 flat = float2(dot(away, frame->right), dot(away, frame->forward));
    return (frame->right * flat.y - frame->forward * flat.x) * rsqrt(max(dot(flat, flat), 1e-12));
}

float3 primaryDirection(Frame* frame, float2 uv) {
    if (frame->parallel != 0) return frame->forward;
    float2 flat = float2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) * float2(frame->tanX, frame->tanY);
    float3 ray = frame->axis + frame->right * flat.x + frame->up * flat.y;
    if (frame->bend.x > 0.0) ray += frame->forward * (bentAhead(frame, flat.x) - 1.0);
    return normalize(ray);
}

float3 primaryOrigin(Frame* frame, float2 uv) {
    if (frame->parallel == 0) return frame->eye;
    float2 ndc = float2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    return frame->eye + frame->right * (ndc.x * frame->tanX) + frame->up * (ndc.y * frame->tanY);
}

float seenFrom(Frame* frame, float3 eye, float3 position) {
    return frame->parallel != 0 ? dot(position - eye, frame->forward) : length(position - eye);
}

float pixelCone(Frame* frame, float distance, uint rows) {
    float cone = 2.0 * frame->tanY / float(rows);
    return frame->parallel != 0 ? cone / max(distance, 1e-2) : cone;
}

float3 unpackLight(uint packed) {
    float scale = exp2(float(int(packed >> 27) - 24));
    return float3(float(packed & 511), float((packed >> 9) & 511), float((packed >> 18) & 511)) * scale;
}

float2 screenPlace(float4 clip) {
    if (clip.w <= 0.0) return float2(-1.0);
    return float2(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
}

float2 projectPrevious(Frame* frame, float3 position) {
    return screenPlace(bent(frame->previousBend, transform(frame->previousViewProjection, position)));
}

float markMoving(float depth, bool moving) {
    return asfloat((asuint(depth) & ~1u) | uint(moving));
}

bool isMoving(float depth) {
    return (asuint(depth) & 1u) != 0;
}

bool isHidden(Frame* frame, float2 uv) {
    if (frame->hidden == nullptr) return false;
    uint2 cell = min(uint2(uv * 64.0), uint2(63));
    return (frame->hidden[cell.y * 2 + (cell.x >> 5)] >> (cell.x & 31) & 1) != 0;
}

bool isShared(Frame* frame, uint2 pixel) {
    return frame->firstEye != nullptr && images[frame->moments][pixel].z >= SHARED_COUNT;
}

bool isAside(Frame* frame, float2 uv) {
    if (frame->fovea == 0.0) return false;
    float2 away = (uv - frame->ahead) * 2.0 * float2(frame->tanX, frame->tanY);
    return dot(away, away) > frame->fovea * frame->fovea;
}

float2 pixelUv(Frame* frame, uint2 pixel) {
    return (float2(pixel) + 0.5 + frame->jitter) / float2(frame->size);
}

float3 worldPosition(Frame* frame, uint2 pixel, float distance) {
    float2 uv = pixelUv(frame, pixel);
    return primaryOrigin(frame, uv) + primaryDirection(frame, uv) * distance;
}

float highlightRoom(Frame* frame, float3 color, float scene) {
    static const float PEAK_NITS = 1000.0;
    float brightest = max(color.r, max(color.g, color.b));
    float above = max(smoothstep(0.0, 1.0, log2(max(scene, 1.0)) / 4.0), pow(smoothstep(0.75, 1.0, brightest), 3.0) * 0.35);
    return lerp(1.0, max(PEAK_NITS / frame->paperWhite, 1.0), above);
}

float3 encodeWide(Frame* frame, float3 color, float room) {
    return pow(max(color, 0.0), 2.2) * (room * frame->paperWhite / 80.0);
}

bool covered(Frame* frame, uint2 pixel) {
    if (frame->overlaySize.x == 0) return false;
    uint2 corner = frame->overlayCorner;
    return all(pixel >= corner) && all(pixel - corner < frame->overlaySize);
}

float3 blendOverlay(Frame* frame, uint2 pixel, uint2 corner, uint2 panelSize, float3 color) {
    uint2 place = pixel - corner;
    if (any(pixel < corner) || any(place >= panelSize)) return color * (frame->overlay[0] >> 24 ? 0.6 : 1.0);
    uint packed = frame->overlay[place.y * panelSize.x + place.x];
    float4 panel = float4(packed & 255, (packed >> 8) & 255, (packed >> 16) & 255, packed >> 24) / 255.0;
    return lerp(color, panel.rgb, panel.a);
}

float3 applyOverlay(Frame* frame, uint2 pixel, float3 color) {
    if (frame->overlaySize.x == 0) return color;
    return blendOverlay(frame, pixel, frame->overlayCorner, frame->overlaySize, color);
}

#endif
