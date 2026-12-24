#if defined(SKY) || defined(COPY) || defined(OVERLAY)
in vec2 corner;
uniform vec3 texel;
#else
in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;
#endif
#ifndef DEPTH_ONLY
out vec4 picture;
#endif

void main() {
#if defined(SKY)
    picture = shadeSky(corner);
#elif defined(COPY)
    picture = copyPicture(corner * 0.5 + 0.5, texel.xy, texel.z);
#elif defined(OVERLAY)
    picture = overlayTexel(corner * 0.5 + 0.5);
#elif defined(VEILS)
    picture = shadeVeil(surfaceUv, worldPosition, worldNormal);
#elif defined(WATER)
    picture = shadeWater(surfaceUv, worldPosition);
#elif defined(DEPTH_ONLY)
    if (CUTOUT) cutHoles(surfaceUv);
#else
    picture = shadeSurface(surfaceUv, worldPosition, worldNormal, origin);
#endif
}
