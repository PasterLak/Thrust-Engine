#ifndef THRUST_INTERIOR_PIXEL
#define THRUST_INTERIOR_PIXEL
#include "primary.slang"

static const float FABRIC_KIND = 0.2;
static const float THIN_LAYER = 0.51;

struct RoomPixel {
    float distance;
    float3 shading;
    float3 normal;
    float3 albedo;
    float roughness;
    float metal;
    float glow;
    float kind;
    float occlusion;
    float coat;
    float sheen;
    bool thin;
};

bool isFabric(float kind) {
    return abs(kind - FABRIC_KIND) < 0.03;
}

bool isThinCloth(float4 material) {
    return isFabric(material.z) && material.x > 0.505;
}

void writeRoomPixel(Frame* frame, uint2 pixel, Surface surface) {
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    glow = glow > 0.002 ? glow : 0.0;
    if (glow > 0.0) surface.albedo = surface.emission / glow;
    bool lit = has(surface.flags, FLAG_GLOW) || finished(surface.finish, FINISH_FLAME);
    float kind = surface.water ? 1.0 : 0.0;
    float layer = surface.metal;
    if (lit) {
        kind = MATTE_KIND;
        layer = 1.0;
    } else if (kind == 0.0 && surface.sheen > 0.0) {
        kind = FABRIC_KIND;
        layer = surface.sheen * 0.49 + (finished(surface.finish, FINISH_THIN) ? THIN_LAYER : 0.0);
    } else if (kind == 0.0 && surface.coat > 0.0) {
        kind = COAT_KIND;
        layer = surface.coat;
    }
    images[frame->normals][pixel] = float4(encodeOct(surface.shading), encodeOct(surface.smooth));
    images[frame->albedo][pixel] = float4(sqrt(saturate(surface.albedo)), surface.roughness);
    images[frame->material][pixel] = float4(layer, sqrt(saturate(glow / 16.0)), kind, surface.occlusion);
}

RoomPixel readRoomPixel(Frame* frame, uint2 pixel) {
    float4 normals = images[frame->normals][pixel];
    float4 packed = images[frame->albedo][pixel];
    float4 material = images[frame->material][pixel];
    RoomPixel room;
    room.distance = images[frame->depth][pixel].r;
    room.shading = decodeOct(normals.xy);
    room.normal = decodeOct(normals.zw);
    room.albedo = packed.rgb * packed.rgb;
    room.roughness = packed.a;
    room.metal = material.x;
    room.glow = material.y * material.y * 16.0;
    room.kind = material.z;
    room.occlusion = material.w;
    room.coat = 0.0;
    room.sheen = 0.0;
    room.thin = isThinCloth(material);
    if (abs(room.kind - COAT_KIND) < 0.005) {
        room.coat = material.x;
        room.metal = 0.0;
    } else if (isFabric(room.kind)) {
        room.sheen = saturate((material.x - (room.thin ? THIN_LAYER : 0.0)) / 0.49);
        room.metal = 0.0;
    }
    return room;
}

#endif
