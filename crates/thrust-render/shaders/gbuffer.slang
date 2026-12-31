#include "brushed.slang"
#include "hair.slang"
#include "primary.slang"
#include "skin_light.slang"
#include "skin_detail.slang"
#include "sweat.slang"
#include "eye.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    float3 eye = primaryOrigin(frame, uv);
    float spread = pixelCone(frame, FAR, frame->size.y);
    Hit hit = {};
    if (!isHidden(frame, uv)) hit = primaryHit(frame, id.xy, eye, direction, spread);
    float distance = hit.valid ? hit.distance : FAR;
    spread = pixelCone(frame, distance, frame->fovea > 0.0 ? frame->outputSize.y : frame->size.y);
    float3 position = eye + direction * distance;
    bool moving = false;
    float3 earlier = hit.valid ? earlierPoint(frame, hit, position, moving) : position;
    float2 motion = projectPrevious(frame, earlier) - uv;
    images[frame->depth][id.xy] = float4(markMoving(distance, moving));
    images[frame->motion][id.xy] = float4(motion, 0.0, 0.0);
    if (!hit.valid) {
        images[frame->normals][id.xy] = float4(0.0);
        images[frame->albedo][id.xy] = float4(0.0);
        images[frame->material][id.xy] = float4(0.0);
        return;
    }
    startNotes(frame, id.xy);
    Surface surface = resolveSeen(frame, hit, eye, direction, spread);
    sendNote(frame, id.xy);
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    glow = glow > 0.002 ? glow : 0.0;
    unloadGlow(surface, glow);
    bool foliage = (surface.flags & FLAG_LEAFY) != 0;
    float kind = surface.water ? 1.0 : foliage ? 0.5 : (surface.flags & FLAG_WINDOW) != 0 ? WINDOW_KIND : surface.snow > 0.5 ? SNOW_KIND : finished(surface.finish, FINISH_GILDED) ? GILDED_KIND : 0.0;
    if (has(surface.flags, FLAG_GLASS)) kind = GLASS_KIND;
    if (has(surface.flags, FLAG_SKIN) && surface.snow < 0.5) {
        GeometryRecord drawn = frame->geometries[hit.geometry];
        kind = SKIN_KIND;
        applySkin(frame, surface, hit, distance * spread / max(abs(dot(surface.normal, direction)), 0.15), true);
        applySweat(frame, surface, hit, distance * spread);
        surface.metal = packScatter(frame->materials[drawn.material].scatter * length(hit.toWorld[0].xyz));
    }
    Material seen = frame->materials[frame->geometries[hit.geometry].material];
    if (kind == 0.0 && isEye(seen)) {
        kind = EYE_KIND;
        surface.metal = packScatter(applyEye(surface, seen, hit, direction, distance * spread));
        Random turned = Random(id.xy, frame->index, 67);
        surface.occlusion = lidShade(frame, position, surface.normal, seen.verge * length(hit.toWorld[0].xyz) * 0.9, turned.next2());
    } else if (has(surface.flags, FLAG_LAYERED) && kind == 0.0) {
        Layers layers = layersOf(seen);
        if (layers.coat + layers.sheen > 0.0) {
            kind = layers.sheen > 0.0 ? SHEEN_KIND : COAT_KIND;
            surface.metal = packLayers(surface.metal, layers);
        } else if (isHair(layers)) {
            Random dither = Random(id.xy, frame->index, 61);
            kind = HAIR_KIND;
            surface.albedo *= strandTone(frame, hit);
            surface.metal = packStrand(surface.shading, strandAt(frame, hit, surface.shading), dither.next());
        } else {
            Random dither = Random(id.xy, frame->index, 61);
            float3 along = groovesAt(frame, hit, surface.shading);
            if (layers.brushed < 0.0) along = cross(surface.shading, along);
            kind = surface.metal > 0.5 ? BRUSHED_METAL_KIND : BRUSHED_KIND;
            surface.metal = packGrooves(surface.shading, along, abs(layers.brushed), dither.next());
        }
    }
    bool lit = (surface.flags & (FLAG_GLOW | FLAG_PORTAL)) != 0;
    if (STUDIO && (lit || (surface.flags & FLAG_PIT) != 0)) {
        kind = MATTE_KIND;
        surface.metal = lit ? 1.0 : 0.0;
    }
    images[frame->normals][id.xy] = float4(encodeOct(surface.shading), encodeOct(surface.normal));
    images[frame->albedo][id.xy] = float4(sqrt(saturate(surface.albedo)), surface.roughness);
    images[frame->material][id.xy] = float4(surface.metal, kind == SKIN_KIND ? surface.mirror : sqrt(saturate(glow / 16.0)), kind, surface.occlusion);
}
